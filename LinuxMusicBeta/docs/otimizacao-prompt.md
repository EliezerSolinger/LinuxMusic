# CPU optimization brief (effects sweep)

Goal: lower the real-time cost of the plugins named in your task, with NO audible or measured change.
Measure: `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/analog-eq-target cargo test --release -q -p lm-session --test it plugin_costs -- --ignored --nocapture 2>&1 | grep COST | grep -E "<ids>"`
(% of one core, stereo, 48 kHz, default state, saw input; the machine is often loaded (load 10-19): repeat, take the best,
and also time the DSP directly with a throwaway single-thread bench (delete it after)). The cost test uses the plugin's
DEFAULT state: also check the plugin's heavier states (loud input, long delays, big sizes, modulation on) when the cost
can depend on them.

Method (in order): 1) profile (sample the hot loop; `perf` is not available on macOS: use a throwaway bench with timers
or `cargo instruments`-free reasoning from the code); 2) the usual culprits: libm calls per sample (exp, pow, log, tanh,
sin) -> tables of the explicit inverse/function (cubic Hermite, error <1e-8) or cheap closed forms (sqrt chains); Newton
per sample -> a table (pattern: `git show a479f5174`, OCD) or warm start + fewer iterations; per-sample work that depends
only on knobs -> move to set(); serial float dependency chains -> independent partial sums / struct-of-arrays so the
compiler vectorizes (pattern: `git show 7a4a8f095`, EMT 140); denormals; allocations on the audio thread; redundant
oversampling; per-sample branching; division -> reciprocal multiplication. 3) re-measure.
Fidelity gates (non-negotiable): the plugin's own tests and lm-dsp tests (record the printed output before and after and
diff it; identical or rounding-level only, and say which lines changed), A/B tests against the circuit/ngspice or against
the original code where they exist (tools/ladspa-ab for the Calf and Guitarix ports; `LM_NGSPICE=1` refs for circuits),
and a sample-level comparison old vs new on a few seconds of signal (report max abs difference). Never weaken a test or
change behaviour; if a speed-up changes the sound, drop it. Chaotic feedback loops can differ at 1e-9: show the old
engine differs from itself under a 1e-9 nudge before accepting a difference.
Rules: work in /private/tmp/claude-501/wt/analog-eq/LinuxMusicBeta; other agents optimize other plugins in the same tree
at the same time: touch only your plugins' files (and additive new helpers in shared files, re-reading before editing).
Commit only your own files by path, message ending `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. Do NOT
push. Disk is nearly full: delete check outputs once read; do not rustfmt generated files. Skip any plugin already under
~0.7 % unless trivially fixable. Final report: per plugin before/after, what changed, what was diffed, what you chose
not to do and why.
