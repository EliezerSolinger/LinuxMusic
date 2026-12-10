# Reviewing a ported LADSPA unit: the brief

You are an independent reviewer of ONE unit of the rack that was ported natively from the LADSPA sets (swh, cmt,
CAPS, TAP) following `docs/ladspa-port-prompt.md` (read it: it is what the author had to do). The coordinator's
message names the unit: its id, its source file `crates/lm-plugins-effects/src/<file>.rs`, its tests
`tests/<file>.rs`, its references `tests/data/<id>/`, its face `crates/lm-gui-plugins/src/panels/rack/<id>.rs`.
Read the unit's entry in `docs/ladspa-port-inventory.md` and the header of its source (its documented departures).

Originals: sources in `legado/plugins/LadspaEffect/{swh,cmt,caps,tap}/`; compiled in
`/Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/`; renderer `/private/tmp/claude-501/wt/ladspa-ab/render`
(`render <so> <Label> 48000 in.f32 out.f32 "port=value" ...`, `--list` shows ports).

## What to look for (real defects, not style)

1. **Faithfulness** where the A/B cases don't reach: compare the port with the original source line by line for
   the other modes, parameter ranges and edge branches, reset/activate, constants that depend on the sample rate.
   Where in doubt, render an extra case with the renderer and compare (the unit's test file shows how its
   references are compared).
2. **Real-time safety**: no allocation, lock or panic in the processing and parameter paths; no unbounded loop;
   NaN/infinity and denormals handled.
3. **Parameter and mode changes**: no clicks or zipper noise. Coordinator's decision (10/12): every LADSPA port
   glides its continuous controls (levels, gains, times/delays, positions, frequencies) even where the original
   steps them per block — use the crate's `knobs.ramp()`/glide as other effects do (e.g. `bass_booster.rs`,
   `dual_filter.rs`). The A/B cases hold their controls constant, so the proofs stand. Add a test that a control
   swept during a tone gives no sample step larger than the tone's own (as other units' click tests do). Choice
   fields that rebuild the unit are exempt.
4. **Departures**: each documented departure is justified and doesn't break anything else.
5. **Honest tests**: the A/B compares the port against the ORIGINAL's output (references not regenerated from the
   port), thresholds as the brief says (-90 dB, or a stated and justified floor plus block energy).
6. **Latency** reported equals what a click test measures.
7. **The face**: every parameter and field present and bound to the right key; legible (render it with
   `LM_RACK_FACES=<dir> cargo test -p lm-gui-plugins --lib rack` or the unit's bench
   `cargo run -p lm-rack-face-dev --bin <id>` and look at the picture).
8. **Mono**: a mono channel behaves sanely (`cargo test -p lm-plugins-effects --test mono`).
9. **Audible at defaults** in every mode — except where the neutral position is the right start: EQ gains and
   shelves start flat (0 dB = unity, not silence), repair tools may leave clean audio untouched. A unit that is
   silent or does nothing because of an inert LADSPA default is a defect; an EQ that starts flat is not.

## What to do

- Run the unit's tests first: `cargo test -p lm-plugins-effects --test <file>`.
- Fix a CONFIRMED defect yourself, minimally, only in the unit's own files, with a test that fails before and
  passes after. Re-bless defaults only if a default had to change (bump the schema version if the blessing asks).
- Don't change a documented, justified departure. If a fix would be a design decision, report it instead.

## Rules

- `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl` in every cargo command. The build lock is shared by many
  agents: be patient, retry, never stop because of someone else's build error.
- Scratch under `/private/tmp/claude-501/s/854307269177/scratchpad/review/<id>/`; delete large files when done.
- No git commands that change the tree. rustfmt only on files you edit heavily (prefer not). Never kill processes
  you did not start. Don't leave background loops running. Touch only your unit's files.
- Finish before reporting: no partial reports.

## Your last message

The unit's verdict: OK, or each defect with severity (high/medium/low), file:line, what it does wrong, fixed or not
(and the test that proves the fix); questions for the coordinator; the tests you ran and their results.
