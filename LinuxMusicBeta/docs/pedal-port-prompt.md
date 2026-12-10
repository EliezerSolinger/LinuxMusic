# Pedal port brief (equations by default, circuit as reference)

Read first: docs/analogicos.md (the TS808 and Klon entries), crates/lm-dsp/src/analog/ts808.rs and klon.rs,
crates/lm-dsp/spice/ts808.cir and klon.cir, crates/lm-dsp/tests/ts808.rs and klon.rs, crates/lm-plugins-analog/src/klon.rs
and tests/klon.rs, and the spice_ab.rs cases for ts808 and klon. Follow that method exactly:

1. Find the real schematic and bill of materials of your pedal on the web (a published schematic or a well-known LTspice/PCB
   project); write `crates/lm-dsp/spice/<id>.cir` with the engine's elements (R, C, L, K, V, VCCS `G`, diodes `D`;
   op-amp = `G` gm 1m into 100Meg with 53 pF pole + follower `Gb 0 o p o 10`; transistors as G/diode approximations).
   BEWARE: write values as decimals (`5.1k`, `3.9n`), never `5k1`/`3n9`: the parser silently misreads them.
2. `crates/lm-dsp/src/analog/<id>.rs`: the equations model (NetworkFilter nodal networks, exact transfer functions,
   Newton for nonlinear nodes, 2x oversampling), `Settings`, `new(rate)`, `set`, `reset`, `process(&mut f32)`;
   add `pub mod` in analog/mod.rs. Test A/B against the circuit in `crates/lm-dsp/tests/<id>.rs` (level within ~0.5 dB,
   THD within 15 %), and add two cases in tests/spice_ab.rs; generate refs with `LM_NGSPICE=1` (ngspice is installed) and
   `git add -f` the refs.
3. Plugin `crates/lm-plugins-analog/src/<id>.rs` (copy klon.rs), `pub mod` in lib.rs, NOT in `ALL`; tests/<id>.rs copied
   from klon.rs; bless defaults with `LM_BLESS_DEFAULTS=1`.
4. Add an entry in docs/analogicos.md (Portuguese, like the others).
Rules: work in /private/tmp/claude-501/wt/analog-eq/LinuxMusicBeta; other agents edit other pedals in the same tree at the
same time, so touch shared files (mod.rs, lib.rs, spice_ab.rs, analogicos.md) only with small single-line/appended edits
via Edit, re-reading first. Build with `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/analog-eq-target cargo ... --release`.
Disk is nearly full: delete check outputs once read. Never rustfmt generated files. Commit ONLY your own files by path
(`git add <paths>`; `git commit`), message ending with
`Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. Do NOT push and do NOT register in `ALL`. No workarounds:
if something cannot be matched, report it honestly. Final report: id, params, A/B numbers, anything unresolved.
Time-varying pedals (CE-2 chorus BBD, Phase 90 LFO, DD-3 delay) need their modulation/time elements modeled too and tested
against the circuit where the engine allows, otherwise by measured response of the static parts plus behavior tests.
