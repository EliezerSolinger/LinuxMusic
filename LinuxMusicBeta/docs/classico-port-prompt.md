# Classic rack unit port brief (Neve / API units)

User rule (09/12): the circuit is the REFERENCE, equations are what plays by default. Read first: docs/analogicos.md (the plan,
the method, and the entries of the Pultec EQP-1A/MEQ-5, the 1176, the 670, the LA-2A, the noise section and the "Custo" notes),
docs/pedal-port-prompt.md and docs/otimizacao-prompt.md (method details and the CPU-cost patterns), and the implementation of
the closest existing unit: for EQs crates/lm-dsp/src/analog/pultec_eqp1a.rs (+ `network.rs`, `sections.rs`, `*_fit.rs`
generators, the transformer/core elements), for compressors urei1176.rs / fairchild670.rs / dbx160x.rs (+ `dynamics` hooks,
`strip_units.rs` if the mixer strip should use it), plus their plugins in crates/lm-plugins-analog, their tests in
crates/lm-dsp/tests and crates/lm-plugins-analog/tests, and the spice_ab cases.

Deliverables, in this order:
1. Find the REAL published schematic and bill of materials (the original unit: e.g. Neve drawings from the public
   service manuals / reputable DIY projects; API from the original schematics / DIY API 550/2500 builds). Cite sources in the
   docs entry; say honestly which parts are read from a schematic, which are a reconstruction from a clone, and which are
   our own deductions. Values as decimals in SPICE (`5.1k`, never `5k1`).
2. `crates/lm-dsp/spice/<id>.cir`: the reference circuit with the engine's elements (R, C, L, K coupling, cores for
   transformers, V, G, diodes, tubes; transistors and op-amps as the existing units do) and `LM_NGSPICE=1` refs
   (`git add -f` the refs); A/B against ngspice in tests/spice_ab.rs.
3. The equations model in crates/lm-dsp/src/analog/<id>.rs (default; nonlinear stages by tables of the explicit inverse /
   cheap closed forms; NO allocation on the audio path: tables allocated in new() and refilled in place; no per-sample
   libm where a table works), tested against the circuit engine (level within ~0.5 dB over knobs/frequency/level, THD
   within 15 %), plus behaviour tests against the manual's/spec numbers (steps, ranges, ratios, attack/release).
4. Noise floor from the published spec (analog/noise.rs conventions) where there is one; level alignment +4 dBu = -18 dBFS.
5. Plugin in crates/lm-plugins-analog/src/<id>.rs (copy the closest plugin, mono and stereo as the unit really is, `unit`
   field if the others have it), `pub mod` in lib.rs, NOT in `ALL`; tests copied from the closest plugin; bless defaults
   (`LM_BLESS_DEFAULTS=1`); contract tests incl. the no-allocation ones must pass.
6. Cost target: under 3 % of a core stereo at 48 kHz (measure with crates/lm-session/tests/plugin_costs.rs; machine is often
   loaded: repeat, best run).
7. An entry in docs/analogicos.md (Portuguese, like the others), and tell the lead the ids/params for the face and browser.

Rules: work in /private/tmp/claude-501/wt/analog-eq/LinuxMusicBeta (CARGO_TARGET_DIR=/private/tmp/claude-501/wt/analog-eq-target,
cargo --release). Other agents port other units in the same tree: shared files (analog/mod.rs, lm-plugins-analog/src/lib.rs,
spice_ab.rs, analogicos.md, network.rs) only with small additive edits, re-reading before editing. Commit ONLY your own files
by path (git add <paths>), message ending `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. Do NOT push and do
NOT register in `ALL`. Disk is nearly full: delete outputs once read; never rustfmt generated files. No workarounds: report
honestly what is not matched. Final report: id, params, sources, A/B numbers, cost, approximations, unresolved.
