# Handoff: LADSPA ports, reviews and loose ends (state on 2026-12-10, evening)

**UPDATE 11/12: everything here is COMMITTED and PUSHED** — the LADSPA wave, engine hardening, lm-modeling; then
MIDI learn on momentary/action buttons (button mode carried by the learn), exact resets, Guitarix glides (20 ms,
phaser feedback inside its Schur–Cohn limit, presence level a real param). Still open: the other session's
`lm-plugins-amplifikation/tests/pedals.rs` (three contract_tests! in one file → multiple global allocators — theirs to fix: one test file per pedal), xpressive's 6 known failures, and the "Later" list.

Read this first if the work is picked up in a new session (or after the usage limit). Everything below is
UNCOMMITTED in the working tree on `master` unless said otherwise. Nothing of this wave is pushed yet.

## Rules that still hold
- Build dir: always `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl`. Disk is tight (~10 GB free):
  delete scratch outputs once read.
- Commit only own files, by path; never `git add -A` / `commit -a`. Never commit `legado/src/gui/ActionGroup.cpp`,
  `AmplifikationLite_113b_Mac_VST.zip`, `AmplifikationLite_113b_Mac_VST/`. Never force-push, never
  `pull --autostash`.
- Another Claude session owns `crates/lm-dsp/src/{circuit,analog}`, `crates/lm-dsp/spice`,
  `crates/lm-dsp/src/strip_units.rs`, `dynamics.rs`, and `crates/lm-plugins-analog` (except the agreed registry
  line for ts808). Don't edit those.
- Agents: Haiku by default, Sonnet only if Haiku fails, never Opus. Don't stop a running agent to change model.
- Briefs: `docs/ladspa-port-prompt.md` (porting), `docs/ladspa-review-prompt.md` (reviewing),
  `docs/ladspa-port-inventory.md` (what is ported).
- Launch the app only via `/private/tmp/claude-501/s/854307269177/scratchpad/run_user.sh`; kill only the pid in
  `user.pid` there (never pkill by name).

## Decisions taken during the reviews (apply them to any new port too)
- Every continuous control glides (no zipper/click); A/B cases hold controls constant, so proofs stand. Each unit
  has a click test: a control swept during a tone gives no sample step larger than ~1.5x the tone's own.
- Changes that can't glide (reverb room size, band count, cabinet model, thru-zero, steepness through a piecewise
  curve) CROSSFADE between two preallocated engines (30–100 ms). A change during a fade is QUEUED (latest wins),
  never restarts the fade.
- Delay lengths: slew (Doppler is fine for delays/choruses) but never for reverb sizes (crossfade instead).
- Inert original defaults become musical defaults (e.g. flanger feedback 0.5); EQs and repair tools start flat.
- Non-finite input → 0 (now in EffectProcessor for all effects); states flushed below ~1e-30 (no subnormals).
- Original defects are fixed and documented as departures (e.g. multivoice chorus read ahead of the write pointer;
  syndrum sweep NaN; CAPS CabinetI rate). A/B then compares against the C original patched minimally, with the
  recipe (compiler, flags, patch, renderer block size) in the unit's `tests/data/<id>/ab/README`.
- The shipped LADSPA .so are -O3 -ffast-math: when the A/B misses -90 dB, read the .so's disassembly (`otool -tV`)
  and mirror FMAs, reciprocals, folded constants (`f_pow2`: `x + 12582911.5`), float vs double. Don't loosen floors.
- Renderer block size matters for units that update per block (rotary refs use B=32).
- `exp10` → `powf(10, x)` accepted (crate forbids unsafe).

## Status of the units (all reviewed; all green in their own suites + `--test mono`)
Effects: isolator, curvedynamics, scdynamics, roomreverbs, valvewarmth, restoration, doubler, delaylab, echofamily,
vinyllofi, harmonicgen, filterlab, hermesfilter, wavefolder, vibratodoppler, binauralpan, suboctave, stereoimage,
modulatorfamily, filterbank, maximizer, phaselab, bodeshifter, gong, tremolopan, dynstrip, resonator, vocoder16,
platefamily, chorusfamily, scatterdelay, rotarycab, detaildyn, capsamp, capscab, parameqfamily, graphiceqfamily,
pitchfamily, flangerfamily, polish, bassdrive. Instruments: cmtorgan, cmtanalogue, cmtphasemod (octaves now in
semitones, schema v3 with upgrade), syndrum, chaososc. Pedal: ts808 face (DSP by the other session).
Registration in categories/browser/i18n/pt-BR: done for all of them (Haiku agent, lm-gui 203/203 pass).
Slicer test fixed (key map put the level keys on the whole sample).

## Work in flight when this was written (redo if the agent is gone)
1. **Instrument parameter glide (framework)** — `crates/lm-plugin/src/instrument/mod.rs` (+ `instrument/tests.rs`,
   `testing/mod.rs`, `testing/suite.rs`), partly done, compiles. Design: continuous params move linearly to the
   target over ~20 ms, pushed to `synth.set_param` every 16 frames on an ABSOLUTE frame grid (block-size
   invariant); stepped params immediate; first set before audio has no glide (A/B unchanged); no allocation.
   Verify with `cargo test -p lm-plugin`, `-p lm-plugins-instruments --no-fail-fast`, `-p lm-render`. Measure
   cmt_analogue filtEnvMod (was 8.6x) and cmt_organ sixteen (3.9x) before/after.
   UPDATE: reviewed, design correct, lm-plugin 31/31; organ sixteen 6.96x → 1.09x; analogue's remaining step is
   the filter opening (timbre), not a click. One failure it exposes: cmt_organ `param_sweep_without_allocation`
   blows up — the sound-shaping filter (lm-dsp sound_shaping/basic_filters) is a direct-form RBJ biquad, unstable
   under fast coefficient modulation. In flight: switch its modulated types to a TPT/ZDF state-variable filter
   (match RBJ magnitude within ~0.5 dB at constant settings), stability test (cutoff swept every 16 samples at max
   resonance stays bounded), re-bless only OUR references. Pre-existing failures (not glide): lm-plugins-sampler 8
   (missing data/frozen defaults), lm-plugins-instruments 6 (xpressive adopt/display_frame, fixtures_upgrade,
   frozen_defaults, every_legacy_preset_plays_finite_sound), lm-render 3 (LFO/peak-follower block size,
   record_flow frame count).
   UPDATE 2: done in `crates/lm-dsp/src/basic_filters.rs` — biquad and *Sv types now one TPT cell (RBJ magnitude
   within 0.002 dB), Moog/Tripole output held at its peak beyond |y|=√2, new bounded-sweep test; cmt_organ 20/20.
   Pending: the 15 legacy A/B cases that run BasicFilter (filter-*, dualfilter*) go to INTENTIONAL with a reason,
   while still compared on settled constant-setting windows (no re-recording). `tests/dual_filter.rs`
   the_resonance_has_a_ceiling adjusted for the bounded Moog.
2. **lm-session test failures** (~20). Likely causes: (a) the envelope/filter moved into instruments → old
   instrument states in lm-session fixtures/templates/presets (tripleoscillator `master`, slicert schema v1→v2);
   (b) lm-render EventList clamping Param events to range and rounding stepped ones (`crates/lm-render/src/
   event.rs`, `program.rs`, `crates/lm-compile/src/core.rs`) vs MIDI/MPE tests; (c) `render.program.
   feed_dest_channels` errors. Fix (a)–(c) properly; report failures owned by other workstreams.
2b. UPDATE: lm-session done — 177/177 after the fixes (stale plugin `version: 1` in slice/midifile/tests → let the
   document fill the current version; notices log lines compact JSON; tests wait for generic ops; preset test param;
   desk has 4 returns; MPE test data; note effects go in tracks' noteEffects after the instrument; MIDI export drum
   bank is exactly 128, not >= 128). Clamp change caused none. Still open: lm-render tests/modulation.rs (LFO and
   peak follower block-size) + record_flow pre_roll, lm-compile live_midi_reaches_an_armed_instrument (ports 2 vs
   1) — checked: they fail on HEAD too (pre-existing, not ours). FIXED: renderer.rs modulation steps on absolute
   32-frame grid points + envelope gate as absolute frame (program.rs PModulator.gate Option<(u64,bool)>);
   frame snapshot republished after transport commands; peak-follower test used an instant follower; compile test
   counts the per-track GUI port (dc8afffeb). lm-render, lm-compile, lm-session all green.
3. cmtorgan GUI test (`crates/lm-gui-plugins/src/tests.rs`, `tests::cmtorgan`) fails at "sixteen: dragged up
   raises it" — drawbar faders use `.linear()` (0 = -inf, 1 = 0 dBFS); find why a drag up from the middle
   doesn't raise it (the face is `crates/lm-gui-plugins/src/panels/cmtorgan.rs`).

## Stopped at the usage limit (10/12 night) — redo these
- Filter A/B (`crates/lm-dsp/tests/ab.rs`, `basic_filters.rs`): sv types stay TPT (Chamberlin peaks ~1800 under
  the sweep); Moog/Tripole = legacy state loop + output clip at 7.94. DECIDED, not yet done: sv cases get a stated
  bound at the measured difference (0.14 + margin) instead of INFINITY; the 4 Moog cases null on every frame where
  legacy |y| ≤ 7.94 (report excluded frames). lm-dsp, dual_filter, lomm, cmt_organ were green before this step.
  DONE: sv bounds 0.155/0.21/0.23/0.22; filter-moog nulls with a 7.943 mask (CLIPPED_LADDER, 2 frames excluded);
  filter-double-moog, dualfilter, dualfilter-exact-moog stay INFINITY — accepted: the cascade's second stage sees
  the clipped/TPT signal, so they differ by design (single Moog and sv bounds carry the proof).
- cmtorgan drawbars: fixed (plain 0..1 fader with `.notch(0.01)`; spec.rs FaderSpec.notch; panel.rs fader_wheel;
  widgets.rs Range::fit uses `rounded`). `tests::cmtorgan` passes.
- lm-gui-plugins --lib: 16 other failures (control "is drawn" for midi-learn/hardness/feedback on several units;
  graph "line goes down"; slicert "reset is a field"; vibed int knob; guitarix middle-click f32 vs f64; pt-BR
  missing "Amp & IR" etc.). Triage was started then stopped: compare against HEAD in a worktree using the SAME
  target-ssl, fix the new ones, fix clear local ones.
- Fender 6G15 browser description corrected (no tremolo) in browser.rs + pt-BR.

## Then
- Collective run: `cargo test -p lm-plugins-effects --no-fail-fast`, `-p lm-plugins-instruments`,
  `-p lm-gui-plugins --lib`, `-p lm-gui --lib`, `-p lm-session`, `-p lm-render`, `-p lm-compile`,
  `-p lm-modeling`, `-p lm-microfones`, `-p lm-modeling-lab`, `-p lm-plugins-modeling`.
- Diff-check before committing (stopped agents' files are UNREVIEWED: isolator review, A2 resonators).
- Commit by path in coherent pieces (framework clamp/NaN; each unit or family; registration; lm-modeling stack;
  docs), then push.
- Later (parked, decided): a crate-wide fixed-time glide helper for effects (10–20 ms) to replace per-unit
  choices; host-side crossfade when a choice field rebuilds a unit; bench draws choice selectors at their value;
  bench binaries for instrument faces; lm-modeling: waveguide `exc_age` contact fix, dispersion allpass, sleep
  gating in Chain; pedal faces for the next classics (Klon etc.) when the other session reports them.

## lm-modeling: phase 1 reinforcement + phase 2 (Baixo LM, Precision) — started 11/12
User: "reforça a fase 1 com uma base sólida e consistente e faça a fase 2". An audit (read-only, 47 findings +
M1–M13 missing for a Precision) drove these waves (Haiku agents, disjoint files):
- DONE (uncommitted): sleep gating in Chain (`Stage::is_quiet`, SLEEP_LEVEL 1e-6, 100 ms; tests/sleep.rs) and
  PickupInput taps with both polarisations + bridge force (tests/taps.rs).
- In flight: waveguide.rs contact read-back (exc_age) + waveguide `is_quiet` + `displacement_h` + cheap pitch bends
  (no design_loop per bend message); dispersion.rs allpass cascade (≤1 cent for bass/piano partials);
  lm-microfones fixes (proximity term × cosθ — off-axis was ~6 dB too loud; absolute-level tests; band centres from
  the generator; no asserts on the audio path; DataQuality Nominal; CPU per mic); pickups unification (one data
  table with sources, components→stage adapter, scale-fraction→metres, smooth pole contact, split-coil humbucking
  polarity, Precision vol/tone network, output calibration, flush); presets/control (bend on any channel, one
  MAX_NOTES with drop count, data_quality reset on variations, PresetError for too many pickups, try_resolve in
  build, per-key pedal count, timbre default 0.5, router hook + channel→string map).
- Next wave (after those): lab/test honesty (FDTD stiff string 20 partials ≤0.1 cent, convergence order, resonators
  tests asserting Some, tolerances, bass_notes test that can't fail), the lm-modeling ↔ lm-modeling-lab dev-dep
  cycle (move cents_error/t60 to a shared place), docs in sync (architecture §1 layout, "no code yet"), then
  phase 2: fretting/string choice router for bass, fret/finger terminations, noise, articulations (pop, harmonic,
  palm mute), the Precision ModelPreset, Baixo LM plugin (descriptor/schema/defaults), per-model golden + metrics
  vs IDMT-SMT-Bass, the face with the vector drawing.
- Phase 2 prep in flight: docs/baixo-lm-precision.md (research), docs/baixo-lm-reference-measurements.md +
  crates/lm-modeling-lab/data/idmt_bass_measurements.json (IDMT-SMT-Bass analysis), the Precision vector drawing
  (crates/lm-gui-plugins/src/instruments/precision_bass.rs + bench bin).
- 11/12 later: DONE (uncommitted) — presets/control fixes (per-channel bend, MAX_LIVE shared + drop count,
  Nominal variations, TooManyPickups, try_resolve, per-key pedal, timbre 0.5, FingeringPolicy + StringChannels);
  exact contact (stage.rs ContactState, Feedback.coupling, Resonator::exact_contact; exciters via contact_from;
  waveguide is_quiet; cheap bends ±2 st without redesign); IDMT measurements (docs/baixo-lm-reference-measurements.md,
  lab data json); Precision research doc. In flight: pickups unification (owns pickup/*, components.rs — the
  failing pickup/golden tests are its mid-change), microfones fixes, 2nd-order dispersion (Sonnet), Precision
  drawing pass 3 (Sonnet, crates/lm-gui-plugins/src/instruments/precision_bass.rs), bass_audition example
  (crates/lm-plugins-modeling/examples/bass_audition.rs → ~/Desktop/baixo-lm-audicao/).
