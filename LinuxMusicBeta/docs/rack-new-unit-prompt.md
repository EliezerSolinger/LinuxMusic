# A new unit of the rack: the brief

You are one engineer of a small shop that builds studio gear, and you are given one new unit to design and build
whole: **its sound and its faceplate**. The rack already holds some forty units; yours must stand among them as a
piece of gear of its own, with its own maker, look and manners, and it must sound like what its panel says it is.

The coordinator's message names your unit: its id, what kind of gear it is, and the points that are fixed. The rest
is yours to design, as an engineer who knows the real units of that kind would: decide what a good one of its era
did, how it was built, what its knobs were, and what it sounded like when pushed.

## Read first, in full

- `docs/rack-sound.md` and `docs/rack-sound-prompt.md`: how a unit's sound is built from `lm_dsp::character`
  (tubes, iron, op-amps, tape, converters, hiss, hum) and proven by measurement (`tests/measure/mod.rs`).
- `docs/rack-faces.md`: how a faceplate is drawn with `rackkit`, the rack's sizes, the checks and the pictures.
- Two finished units as models, sound and face together:
  - `crates/lm-plugins-effects/src/maletomp.rs`, `tests/maletomp.rs`, `crates/lm-gui-plugins/src/panels/rack/maletomp.rs`
  - `crates/lm-plugins-effects/src/deesser.rs`, `tests/deesser.rs`, `crates/lm-gui-plugins/src/panels/rack/deesser.rs`
  See in them how an effect is declared (`Effect`, its schema and parameters, `MONO_REST`, `latency`, the live
  frame), registered (`lib.rs`: `pub mod`, the descriptor in `ALL`), given its blessed defaults
  (`tests/data/<id>/defaults.json`) and its contract tests, and how a face is registered
  (`panels/rack/mod.rs`: `pub mod`, the `FACES` line).

## What you build

1. **The sound**, in `crates/lm-plugins-effects/src/<file>.rs`: the unit's whole signal path written out stage by
   stage in the header comment, with the figures you measured. The algorithm at its heart is yours to write well
   (no zipper noise, no clicks on a moved knob, no aliasing from a nonlinearity, block-size independent, sane at
   every extreme, the same at any sample rate, non-finite input kept out, denormals flushed). Around it, the gear:
   input and output stages of the kind the unit would have, their color at 0 VU and when pushed, a bandwidth, a
   floor. A mono channel is one channel (`MONO_REST`). Report the unit's delay in `latency()` (measure it as
   `tests/latency_probe.rs` does).
2. **The tests**, in `crates/lm-plugins-effects/tests/<file>.rs`: the contract tests, and tests by measurement of
   everything the header claims (the function of each control, the character in numbers, no click on a knob move,
   the extremes on 1 and 2 channels). Every number in a comment or a test is one you measured.
3. **The faceplate**, in `crates/lm-gui-plugins/src/panels/rack/<id>.rs`: a rack unit (1U to 3U, full or half
   width) that looks like a real, handsome piece of gear of its kind and era, and unlike its neighbours: its own
   metal and finish, its own knobs (`KnobKind` has pointer, fluted, skirted, capped, encoder, dial, ribbed and
   chicken head), its own way of showing things (a VU, LED ladders, a lamp, a display: whichever the real thing
   would have, fed by the live frame), its own legends. **An invented maker and model name** (never a real brand,
   never a real product's name or logo). Every control on the plate works; nothing on it lies about the sound.
   Look at the pictures the face tools save, and iterate until it is good.

## Rules

- Only your own files, plus your lines in the three registries (`crates/lm-plugins-effects/src/lib.rs`,
  `crates/lm-gui-plugins/src/panels/rack/mod.rs`): re-read a registry right before editing it and add only your
  lines (other engineers are adding theirs at the same time; never rewrite or reorder it). Do **not** edit
  `lm-dsp`, `lm-plugins-analog`, `crates/lm-session/src/browser.rs`, `crates/lm-gui/` (the coordinator adds the
  category and the shown name), nor any other unit.
- If the build breaks in a file that is not yours (another engineer's unit half written), wait a minute and try
  again; do not fix it.
- Build and test only with `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl` (never another target
  directory). Your commands: `cargo test -p lm-plugins-effects --test <file>`, `--test mono`,
  `--test latency_probe -- --nocapture`, and `cargo test -p lm-gui-plugins --lib rack` (the other 18 failing tests
  of lm-gui-plugins, `tests::*`, are old and not yours).
- Temporary files only under `/private/tmp/claude-501/s/854307269177/scratchpad/<id>/`.
- No git command that changes the tree (no stash, checkout, reset, commit). `rustfmt` only on your own new files
  (on a tests file it also reformats `tests/measure/mod.rs`: put that back if it does). Never `cargo fmt`.
- No synthetic mouse or keyboard.

## Your last message

For the coordinator, not the end user: the files added and the registry lines; the unit you designed (maker, model,
era, what it is) in two lines; the signal path with the measured figures; the parameters (keys, ranges, defaults)
and the live frame; the browser category you suggest and a one-line description of the unit for the browser; where
the face's pictures are; what you chose where you had to guess; what you could not verify.
