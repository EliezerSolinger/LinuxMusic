# Porting one Calf effect: the brief

You port **one** effect of the Calf Studio Gear suite from its C++ to the program's Rust, so that it sounds the same as
the original (proven sample by sample), and you give it a rack face of the Calf family. The coordinator's message
names your unit: its Calf class, its LADSPA label, the id and the file names to use.

## Where things are

- **The original C++**: `legado/plugins/LadspaEffect/calf/veal/src/` (read only). The DSP of each effect is in
  `modules_comp.cpp`, `modules_delay.cpp`, `modules_dist.cpp`, `modules_filter.cpp`, `modules_limit.cpp`,
  `modules_mod.cpp`, `modules_tools.cpp` (and their headers in `src/calf/modules_*.h`), built on the primitives in
  `src/calf/` (`biquad.h`, `onepole.h`, `delay.h`, `inertia.h`, `envelope.h`, `audio_fx.h`/`audio_fx.cpp`,
  `primitives.h`, `multichorus.h`...). The parameters (names, ranges, defaults, units, steps) are in
  `src/metadata.cpp`: **those are the defaults to use**, not the LADSPA wrapper's approximate ones.
- **The program's effects**: read `docs/rack-sound.md` (the `Effect` trait, `MONO_REST`, `latency()`, the live frame,
  tests by measurement in `tests/measure/mod.rs`) and `docs/rack-faces.md` (the rack, its sizes, `rackkit`, the face
  checks and pictures). Model to copy for declaration, registry, blessed defaults (`LM_BLESS_DEFAULTS=1`), contract
  tests and a face: `crates/lm-plugins-effects/src/deesser.rs`, `tests/deesser.rs`,
  `crates/lm-gui-plugins/src/panels/rack/deesser.rs`.
- **The reference renderer** (fixed on 09/12: Calf writes each control's default into its port when it is
  connected; the renderer now puts the chosen values back, so settings other than the defaults are applied): `tools/ladspa-ab/render.c`, built at `/private/tmp/claude-501/wt/ladspa-ab/render`
  (if it is missing: `cc -O2 -o /private/tmp/claude-501/wt/ladspa-ab/render tools/ladspa-ab/render.c`). It runs the
  original Calf effect from the compiled library `/Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/veal.so`
  over a file of interleaved f32 samples. `render <veal.so> <Label> <rate> --list` prints the ports;
  `render <veal.so> <Label> 48000 in.f32 out.f32 "Port name=value" ...` renders.

## What you build

1. **The port**, in `crates/lm-plugins-effects/src/calf/<file>.rs`, registered with `pub mod <file>;` in
   `src/calf/mod.rs` and its descriptor in `ALL` in `src/lib.rs` (re-read those two files right before editing them
   and add only your lines: other engineers add theirs at the same time). Id `calf-<name>`, the shown name key
   `plugin.calf-<name>.name`.
   - The same algorithm as the C++, line by line where it matters: same filters, same coefficients, same envelope
     and smoothing (Calf's `inertia`), same order of operations, same internal oversampling or decimation, the same
     parameter laws. Use f64 where the C++ uses double. Where the C++ has a clear bug (a NaN path, a denormal stall,
     a click), you may fix it only if the A/B still holds on normal material, and say so in the header.
   - Parameters: the same set, the same names (as keys), **the same units, ranges, scales and defaults as
     `metadata.cpp`** (a gain Calf keeps as a linear factor 0.015625..64 stays a linear factor; do not convert to dB
     or percent: the generated face formats values the way Calf does). A parameter that is a list of named
     choices is a choice FIELD with named keys (never a bare index). Meters and outputs that Calf shows (gain
     reduction, levels, a clip LED) go to the live frame for the face. The bypass parameter is not ported (the rack
     bypasses).
   - Mono channels (`MONO_REST`), `latency()` (as the C++ reports it), no allocation in `process`, no click on a
     moved knob beyond what the original does.
   - The header comment: what the unit is, its signal path, the Calf copyright line of the source file you ported
     (copy it), and "LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later".
2. **The A/B test**, in `crates/lm-plugins-effects/tests/calf_<file>.rs`: a few cases (the defaults; two or three
   settings that exercise the effect's character; a hot signal; for time-varying effects long enough to cover a
   cycle) on test signals (a sine, a sweep, a burst, noise from a fixed seed: generate them in the test with a
   function you also use to write the input file). References: render them once with the renderer into
   `crates/lm-plugins-effects/tests/data/calf/<name>/<case>.f32` (keep each short: at most 0.3 s of stereo at
   48 kHz, at most 300 KB per unit in all) with a small script or a test helper behind an env var; commit only the
   files, and write the exact renderer command lines into a `README` next to them. The test compares the port with
   each reference: the residue at least 90 dB under the signal (`measure::residue_dbfs`-style, or the peak of the
   difference), after removing any constant latency difference you can explain. Plus the contract tests, and the
   mono test (`--test mono`) must pass. If a case cannot null (a random generator inside the effect: seed it like
   the original; a feature that depends on the host's block size), say why and compare statistics instead.
3. **The rack face is not yours to draw.** Calf's own GUI is a rack unit, and every Calf face is generated from
   Calf's GUI description (`gui/gui/<unit>.xml`) by the shared renderer in `crates/lm-gui-plugins/src/panels/calf/`.
   What you do for it: keep Calf's parameter names as the port's keys (`level_in`, `time_l`...; a choice parameter
   becomes a field of the same name), put Calf's meters and LEDs in the live frame in the order the renderer
   documents, and run `cargo test -p lm-gui-plugins --lib calf` to see your unit's face rendered: if a parameter of
   the XML is missing from your port, or the renderer does not know an element your XML uses, report it.

## Rules

- Only your own files, plus your lines in `src/calf/mod.rs`, `src/lib.rs` and `panels/rack/mod.rs`. Do not edit
  `legado/`, `lm-dsp`, `lm-plugins-analog`, `crates/lm-session/src/browser.rs` or `crates/lm-gui/` (the
  coordinator adds the shown name and the category), nor any other unit.
- If the build breaks in a file that is not yours, wait a minute and retry; do not fix it.
- Build and test only with `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl`. Your commands:
  `cargo test -p lm-plugins-effects --test calf_<file>`, `--test mono`, `cargo test -p lm-gui-plugins --lib rack`.
- Temporary files only under `/private/tmp/claude-501/s/854307269177/scratchpad/calf/<name>/`.
- No git command that changes the tree. `rustfmt` only on your own new files (on a tests file it also reformats
  `tests/measure/mod.rs`: put that back if it does). Never `cargo fmt`. No synthetic mouse or keyboard. Never kill a
  process you did not start.

## Your last message

For the coordinator: the files and registry lines; the parameters (keys, ranges, defaults; the fields and their
keys); the live frame; the A/B cases and the residue of each (numbers); any departure from the C++ and why; the face
(size, the pictures' paths); a one-line description for the browser; what you could not do.
