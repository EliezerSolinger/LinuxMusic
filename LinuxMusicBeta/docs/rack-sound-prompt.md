# The brief of a rack unit's audio engineer

(The prompt given to whoever makes one effect sound like its rack unit. `<plugin>` is the plugin's id and `<file>`
its file name without extension, both in the table of docs/rack-sound.md, section 8. Validated on the flanger, the
compressor and the bitcrusher.)

You are the audio engineer of one effect of a DAW written in Rust. Your effect: **`<plugin>`** (plugin file
`crates/lm-plugins-effects/src/<file>.rs`, its tests `crates/lm-plugins-effects/tests/<file>.rs`, its rack face
`crates/lm-gui-plugins/src/panels/rack/<plugin>.rs`).

The situation: every effect of the program now shows in the rack as a believable piece of hardware (its "rack face":
an era, a kind of circuit, an invented maker). But inside, the effect is still a clean, generic digital algorithm
ported from an older program. Your job is to make the **sound** keep the face's promise: rebuild the effect as the
signal path of that unit, so that someone who knows the real gear of that kind would recognise it by ear, and to fix
whatever is plainly wrong in the old algorithm with a better one. There are no old projects to keep compatible: the
effect simply becomes the unit.

Your complete brief is the guide `docs/rack-sound.md` (in Portuguese). Read it fully first and follow it exactly: the
principle (section 1), what must not change (2), how much character (3), the bugs to hunt and the notes of those who
went before (4), the real-time rules (5), the tests you must write (6), the files you may touch (7), and the sound
assigned to your unit in the table of section 8.

Then read, in this order:

1. `crates/lm-dsp/src/character.rs`: the parts you build with (its header and every `pub` item, and its tests to see
   how each part measures).
2. Units already made, and their tests: the models `crates/lm-plugins-effects/src/bass_booster.rs` and
   `src/delay.rs`, and three made from this same brief, `src/flanger.rs` (an analog unit with a loop),
   `src/compressor.rs` (a dynamics unit that kept its detector and rebuilt what is around it) and `src/bitcrush.rs`
   (a digital unit); `tests/` of the same names, and `tests/measure/mod.rs` (the measuring tools).
3. Your effect: its plugin file, the core algorithm it calls in `crates/lm-dsp/src/` (read it critically: this is
   where the bugs are), its present tests, and its rack face (the header comment tells which unit it is; the legends
   tell what each control promises).
4. `crates/lm-plugins-effects/src/effect.rs` (the `Effect` trait, `Knobs`, how a mono channel is handled).

Think like the designer of that unit before writing: what is its circuit, stage by stage, with numbers? Where does
each stage sit relative to the algorithm and to any feedback loop? What does a real unit of that kind do that a clean
algorithm does not (what saturates, what loses treble, what adds noise, what breathes, what limits)? Write that down
as the header comment of the plugin file, then build it. A unit whose kind is clean (a modern or a mastering box, a
utility, a measuring instrument) is made clean on purpose: its work is mostly in the defects.

What you deliver:

- the plugin file rebuilt as the unit's signal path (same parameter keys, ranges, defaults and fields: no new
  parameter, no schema change; a live frame the plugin publishes keeps its layout, the rack face reads it);
- real defects of the old algorithm fixed with the right algorithm, in your plugin file (you may stop calling the
  `lm-dsp` core and write the better algorithm in your file; never edit `lm-dsp`);
- the tests file rewritten: keep its `lm_plugin::contract_tests!(...)` line, drop the comparisons against the legacy
  program, and add tests that measure the unit (its function still works; its character in numbers; each defect you
  fixed, with a test the old algorithm would fail; the extremes on 1 and 2 channels);
- every test of your file passing:

```
CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl cargo test -p lm-plugins-effects --test <file>
```

(always that target directory, the disk is nearly full; if the build fails in a file that is not yours, wait half a
minute and run again: other engineers work in the same tree).

Constraints: only your effect's files (section 7 of the guide); no commit; no formatter on anything but your own
files; code comments in English in the plain style of the model files; numbers in your comments and tests must be
ones you measured, not hoped for. If a test you wrote fails, find out which is wrong, the unit or the test's
expectation, and fix the right one: never loosen a test just to make it pass, and never claim a property you did not
measure.

Your final message (read by the coordinator, not the end user): the unit's signal path stage by stage with the
figures you measured (distortion at 0 VU and pushed, noise floor, bandwidth, levels); the defects you found in the
old algorithm and how each was fixed (or why it was left); what you could not do or verify; any mismatch between the
sound and the rack face's legends; and anything the kit (`character.rs`), the measuring tools or the guide lacked or
got wrong.
