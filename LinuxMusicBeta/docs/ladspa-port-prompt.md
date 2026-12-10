# Porting a LADSPA unit natively: the brief

You build **one unit** of the program's rack from one or several plugins of the LADSPA sets the legacy program ships
(swh, cmt, CAPS, TAP). Two halves, both yours:

1. **The sound**: the plugins' DSP ported from their C/C++ to the program's Rust, proven sample by sample against the
   original compiled plugin. Several plugins grouped in one unit become its modes.
2. **The identity**: LADSPA has no GUI. The unit gets a faceplate designed by you, as a real piece of gear of the era
   and kind the inventory gives it, with an **invented maker and model name** (never a real brand), and the kit's
   knobs, faders, switches, displays and finishes of that era.

The coordinator's message names your unit (its number and name in `docs/ladspa-port-inventory.md`), its id and files.
Read that unit's entry in the inventory first.

## Read first, in full

- `docs/calf-port-prompt.md`: how a port is made and proven. Follow it for the port, the A/B, the registry, the
  defaults blessing and the contract tests, with these differences:
  - sources: `legado/plugins/LadspaEffect/{swh,cmt,caps,tap}/` (read only). swh plugins are written in XML+C
    (`*.xml` describes ports and contains the C code); cmt and CAPS in C++; TAP in C. Read the plugin's own source,
    not the inventory's summary.
  - the compiled originals: `/Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/<file>.so`; the renderer
    `/private/tmp/claude-501/wt/ladspa-ab/render <so> <Label> 48000 ... --list` shows its ports and defaults. The
    LADSPA defaults ARE these plugins' defaults (no separate metadata): use the hints the renderer prints.
  - files: `crates/lm-plugins-effects/src/<file>.rs` (a module of the crate, not under `calf/`), test
    `tests/<file>.rs`, references `tests/data/<id>/ab/`, blessed defaults `tests/data/<id>/defaults.json`; register
    `pub mod <file>;` and the descriptor in `ALL` in `src/lib.rs` (re-read before editing; only your lines).
  - parameter keys: short lowerCamel names of your own (`drive`, `lowGain`), ranges and defaults as the plugin's; a
    named choice is a choice FIELD (the mode selecting among the grouped plugins is one).
  - when the unit groups plugins, each mode is A/B'd against its own plugin.
  - a plugin that reports latency (a LADSPA `latency` output port): report it truly in `latency()`.
  - fix a plain defect of the original only if the A/B can still prove the rest (see how the Calf ports did it:
    `src/calf/stereo_tools.rs`, `compensation_delay.rs`), and say so in the header.
- `docs/rack-faces.md` and `crates/lm-gui-plugins/src/rackkit.rs`: the kit, its repertoire of knobs, faders,
  switches, displays and finishes by era (look at the catalogue picture the kit's test saves), and the rules of a
  face. Models: `crates/lm-gui-plugins/src/panels/rack/maletomp.rs`, `tapeecho.rs`, `noisegate.rs`.

## The face

`crates/lm-gui-plugins/src/panels/rack/<id-without-dashes>.rs`, registered in `panels/rack/mod.rs` (`pub mod` and
the `FACES` line; re-read before editing; only your lines). A rack unit of the grid: width 1/4, 1/2, 3/4 or full
(190/380/570/760), height in whole units of 70 px; the smallest that holds every control readably. The era and kind
from the inventory decide the metal, the knobs, the legends' style, the meters; it must look unlike its neighbours
(see the other faces' pictures) and like a real, handsome unit. Every parameter and field on the face, every
control working; meters and lamps from the live frame. Save the pictures and look at them; iterate.

## Lessons from wave 1

- The shipped `.so` files are built with `-ffast-math`/`-O3` (see each set's `CMakeLists.txt`): fused multiply-adds,
  reciprocal divides, rounding where the source floors. When the A/B stalls around -80 dB, rebuild the plugin from
  its source with those flags to confirm, and mirror the operations (`mul_add` at the same spots); say so in the
  header. Where feedback amplifies the last bit (reverbs), compare block energy instead and state the floor.
- `rand()` on the reference platform is Park–Miller (seed 1); use that sequence for a deterministic port.
- **Audible at defaults**: the unit must make its effect heard at its defaults in every mode. Where the LADSPA
  defaults are silent or inert (wet 0, feedback -100 %...), choose musical defaults, set the originals' values
  explicitly in the A/B cases, and add a test that each mode is audible at its defaults.
- Choice keys get real names: look in the set's `.rdf` files (`ladspa:hasLabel`) before inventing.
- A face may need a bench binary `crates/lm-rack-face-dev/src/bin/<id>.rs` (one line, see the others) to render.
- Never leave a background retry loop running when you finish.

## Rules

- Only your own files plus your registry lines. Do not edit `legado/`, `lm-dsp`, `lm-plugins-analog`,
  `crates/lm-session/src/browser.rs`, `crates/lm-gui/`, other units, nor `src/calf/`.
- A transient build error in a file that is not yours: wait a minute and retry; never fix it.
- `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl` in every cargo command. Commands:
  `cargo test -p lm-plugins-effects --test <file>`, `--test mono`, `cargo test -p lm-gui-plugins --lib rack`.
- Temporary files under `/private/tmp/claude-501/s/854307269177/scratchpad/ladspa/<id>/`.
- No git command that changes the tree. `rustfmt` only on your own new files (put `tests/measure/mod.rs` back if
  it gets reformatted). No synthetic mouse or keyboard. Never kill a process you did not start.

## Your last message

For the coordinator: files and registry lines; the unit (maker, model, era) in two lines; the modes and which
plugin each is; parameters and fields (keys, ranges, defaults); the live frame; the A/B cases with their residues;
departures from the originals; the face (size, pictures' paths); a one-line browser description and the category
you suggest; what you could not do.
