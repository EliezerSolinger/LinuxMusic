# Audit of the Baixo LM work, c909f75b2..HEAD (2026-12-15)

Read-only audit. Scope: lm-modeling, lm-plugins-modeling, lm-performer, lm-gui-plugins (baixo_lm panel, instruments),
lm-plugin, lm-render. Commits: 05ab803bf, 15f1c8f6b, a442f0443, 82430bcdf, b210429d1, a09bb913f, 830a2c493 (Juicy
work out of scope; the `bass_rate_level` slap issue ignored as told).

Tests I ran (release, `CARGO_TARGET_DIR=/private/tmp/claude-501/wt/target-ssl`): `loop_t60_rate` (both tests pass:
measured rate spread 0.026, key step 0.026, curve distance 0.036 against bounds 0.03/0.10/0.05-0.10; the two tests take
370 s together), `rail_read_glide` (slide 1.18x / 1.10x, vibrato 1.06x / 1.07x against the 1.5x bound),
`exciter_pitch_change` (5 pass), and `resonate::loss::tests::dc_gain...` (runs 0 tests, see finding 1). I did not run
the lm-performer, lm-gui-plugins or full lm-plugins-modeling suites (the build lock was held by the other agent for
long stretches). Line numbers are those of HEAD (830a2c493) at the time of reading; the other agent is editing
lm-modeling, so they may drift.

Severity order: bug, test weakness, rule violation, design debt, nit.

---

## BUG

### 1. A loss-filter test lost its `#[test]` and is dead (and would fail if revived)
`crates/lm-modeling/src/resonate/loss.rs:1170` `fn dc_gain_stays_below_one_after_f32_rounding`. Commit 830a2c493
inserted `fit_t60_per_partial...`-style test code (the `amp`/`delay` sinusoid check ending at line 1168) just above it and
the attribute went with the old position: the function has no `#[test]`. `cargo test ... dc_gain` reports "running 0
tests" and rustc warns "function ... is never used".
Why it matters: this was the guard that the loop filter's DC gain stays below 1 after f32 rounding (a loop whose DC gain
is >= 1 never decays). Reviving it as written would fail: the helper `one_poles` (line 1031) builds `1/(1 - p z^-1)`
sections, whose DC gain is `g/(1-p)` (the commit itself changed the neighbouring DC assertion from 0.9 to 1.8 for this),
so `(0.99999, 0.3)` gives 1.43. The old `LossFit { g, p }` was normalised; the new helper is not passive.
Fix: restore `#[test]`, and drive it with real fits (`fit_loss_floored` for a set of curves and rates) and with passive
section constructions, asserting `LossFilter::dc_gain() < 1` after the f32 cast. Add a `#![deny(dead_code)]`-style
check for test modules (or `cargo test` with `-D warnings` in CI) so a lost attribute cannot hide again.

### 2. The Höfner's "stock flatwound" strings are never used; every model's own string set is ignored
`crates/lm-modeling/src/models/precision.rs:640-672` (`string_params`) always builds from `T60_FS` and
`ROUNDWOUND_NICKEL_045_105`, and applies `FLATWOUND_SS` only when the state's `strings` choice is flatwound
(`bass.rs:316`, default `"roundwound"`; `Build::of` at `precision.rs:131` sets `flatwound: false`).
`hofner_500_1.rs:22,150` declares `strings: Pick::Use(&HOFNER_FLATWOUND_30)` and the SR506 `ROUNDWOUND_NICKEL_6_032_130`
(`ibanez_sr506.rs:196`), but those layers are not read by the chain (the gauge comes from `StringLayout`, the T60 curve
is the one Precision curve for every model, the Jazz/StingRay/V sets are "[guess] 45-105" in comments only).
Evidence: `voice_params` even calls `ROUNDWOUND_NICKEL_045_105.try_resolve()` only "as ever: a bug of the data is caught
here".
Why it matters: the Höfner defaults to roundwound in the sound while its documentation and preset say flatwound
(the claim itself is "[brief; not verified]"); the preset data is decoration, and "model = preset" is untrue for strings.
Fix: make the model's `ModelPreset.strings` the source of the string params (T60 curve, density, inharmonicity, winding),
let `strings` (round/flat) be an override of the preset's default only when the user chose, and default the Höfner to
what the preset says once the fact is verified (or mark the preset `[guess]` and keep the roundwound default honest).

---

## TEST WEAKNESS

### 3. Bow test accepts "stuck forever" OR "aperiodic" above F_max
`crates/lm-modeling/src/excite/bow.rs:304-315` (`schelleng_corners`). Changed from `hi < 0.85` to
`stuck_hi > 0.98 || hi < 0.85`, with a comment that a choked note is also "above F_max". Two problems:
(a) it is an either/or assertion, so a bow that never releases for any reason (a solver bug, a sign error in the friction
slope, a lost `coupling`) now passes; (b) the physics is not settled by the comment. Schelleng/Woodhouse: above `F_max`
the Helmholtz motion is lost and the note becomes raucous or crushed (multiple slips per period, noise-like); a rigid bow
with ideal Coulomb friction and no hair compliance can genuinely lock, but a real bow hair/rosin contact has finite
compliance, so "locked for 100 % of 0.5 s" is a property of this friction model, not of the physical regime the test
claims to check. The change also was caused by the test switching from `Exciter::force` (contact read one sample late) to
`force_at(w.contact_state())` (lines 244-251): the test no longer exercises the trait path the other callers use, and the
comment says the trait path "chatters at the top of the band" - a known defect left in `Exciter::force`.
Fix: decide which regime the model is meant to produce above `F_max` and assert exactly that (aperiodic with a measured
number of slips per period, or locked with an explicit documented compliance-free idealisation), and add a case that shows
the bow does release when force is lowered again. Either fix `Exciter::force` for the bow (the contact must be read with
zero delay, as the chain does) or remove the trait path for contact exciters, instead of keeping a path known to chatter.

### 4. The pluck-onset metric was redefined, not tolerance-widened, but it weakens what the test sees
`crates/lm-modeling/tests/exciter_pitch_change.rs:93-110`. The onset was "first sample over 10 % of peak"; it is now the
frame by which half the strike's energy has arrived over a 100 ms window. The bound `onset_tol` (12 frames) is unchanged.
A median of the energy over 4800 frames is dominated by the decay shape: two strikes with the same onset but a different
decay rate (which is exactly what the changed loss filter changes) move the median, and a strike delayed by a few samples
moves it only by those samples, so the test now measures "decay shape + delay" rather than "when it started". The stated
reason (the lossless read leaves a sharp leading edge) is a reason to window the onset search (first 5 ms, threshold on a
smoothed envelope), not to move to a whole-window energy median.
Fix: define the onset on the first few ms (threshold on the envelope of the first N ms), keep the 12-frame bound, and
report both strikes' decay separately so they cannot cancel.

### 5. `loop_t60_rate` skips the partials that would expose a too-fast decay
`crates/lm-modeling/tests/loop_t60_rate.rs:62-72`. `t60_of` returns `None` for any partial whose envelope peak is more than
30 dB under the fundamental's, and `table` drops them. The stated reason is the pluck-position null (`sin(k pi beta) ~ 0`),
which is legitimate for a few k, but the criterion is level-based, so it also skips a partial that is quiet because the loss
at its frequency is far too high (a fast decay has a low envelope peak). There is no assertion on how many partials were
measured per key and rate, so the test can silently measure nothing at the top of the band (only the fundamental and low
partials survive at high keys; partials above 5 kHz and above 0.4 fs are excluded by design). Also, `RATE_SPREAD` is only
checked when `v.len() > 1`.
Fix: skip by the analytic null (compute `|sin(k pi beta)|` from `excite_pos` and skip only k where it is < a small bound),
assert a minimum count of measured partials per key/rate (e.g. all partials below 3 kHz), and assert the skipped set equals
the predicted null set.

### 6. Tolerances in `loop_t60_rate` and `damper` are not tied to a requirement; one is stale
- `loop_t60_rate.rs:117-120`: the bounds (5 %, 10 %, 3 %, 10 %) were "set by the targets of the loss fit" and the commit says
  the fit was tuned until it passed (measured 3.6 % / 2.6 % / 2.6 %). The bounds are tight, so this is acceptable, but
  they derive from the fit's own result; no perceptual or literature number backs 3 % across rates.
- `crates/lm-modeling/tests/damper.rs:137` `(84, 0.32)`: key 84 is allowed 32 % while others get 20 %, because the old
  fit left it "+28 %, pinned to its own measured value so that it cannot get worse unseen". The new fit gives the
  fundamental within 3 % at every key, so this exception is obsolete and the 20 % (and the `ring / (4/6) within 0.2`
  bound at line 125) are loose by a factor of 6.
Fix: tighten damper.rs to the fit's real accuracy (e.g. 8 % for every key, no exception), and write down in the test why
each bound is what it is.

### 7. The polarisation "reference" now blesses itself
`crates/lm-modeling/tests/polarisation.rs:100-140` and the two `.f32` goldens. The reference was the render of the code
before the polarisations (an independent baseline: "a single-polarisation string must still equal the old one"). It was
regenerated from the current code, the residual bounds were "kept", and the test itself contains an `LM_WRITE_GOLDEN`
branch that overwrites the reference when the env var is set (`polarisation.rs:113-116, 136`). Now the comparison is code
against its own earlier output with the bounds calibrated ("measured x ~1.15") to the old residual; the independence that
made it a regression test of the polarisation work is gone, and any future change can be blessed with one env var that
is read inside the test body (no bless policy, no revision number, unlike `lm_modeling::golden`).
Fix: use `lm_modeling::golden::check_golden` (revision, tolerance in dB, `LM_BLESS=1` policy) for both references, record in
the golden the commit that made it, and keep an independent invariant (energy, T60, spectrum vs the loss design) as the
real regression guard for "polarisation off == plain string".

### 8. Goldens re-blessed by bumping revisions with no recorded delta
`bass.rs` tests (`the_default_model_has_a_golden_render`, `golden_phrase`): revisions 5->6 and 1->2/3->4 and the six
`.golden` files changed in 830a2c493 and a09bb913f. The commit message records no dB delta per golden. A re-bless is the
right action after an intended change, but the size of the move is the evidence the change was only the intended one.
Fix: print/record the old-vs-new spectral distance when blessing and put it in the commit message.

### 9. Glide-click test covers one rate, one string, one read path
`crates/lm-modeling/tests/rail_read_glide.rs`. Measured 1.18x/1.06x against a 1.5x bound (good and principled), but only at
48 kHz on one string, only the vertical plane (the second plane's `RailRead` in `polarisation.rs` is not exercised), and
nothing proves the whole-sample step at `p - m = 1.5` actually occurs during the glide (the slide goes two semitones, a
fraction of the range the allpass needs to cross 1.5).
Fix: parametrise over 44.1/96/192 kHz and low/high strings, include the polarised string, and assert (from the
coefficient trace) that at least one `m` step occurred in the window.

### 10. Performer block-size tests do not use the required sizes or a varying body snapshot
`crates/lm-performer/src/fretted/bass.rs:1311-1323, 2216-2228`: block sizes `[512 ref, 32, 64, 4096]` and `[512, 32, 4096]`,
always with `FrettedSnap::default()` (no string ringing). The standing set is 32/64/100/256/441/1024, and the body snapshot
(read per block via `ringing_for`) is the one input that can depend on the block cut, as `snapshot.rs:2` itself says
("so it does not depend on the host's block size"). Nothing tests a seek (generation change) with warm-up spread at
`MAX_WARM_PER_BLOCK = 8` per block (`core/mod.rs:223-275`) across block sizes: with a 32-sample block the replay of
32 behind notes takes 4 blocks, with 4096 one block, and the only test (`horizon.rs:445`) asserts the budget, not equality
of the resulting plan.
Fix: sweep all six block sizes, with a snapshot derived from the committed plan (sounding strings), and a test that seeks
mid-phrase and compares the first decided notes across block sizes.

### 11. `origins` overflow silently degrades per block
`crates/lm-render/src/lookahead.rs:164-169` (`origin()` drops a note-on when `origins` is full) and `MAX_VISITED`
truncation (line 262). Both depend on how many note-ons fall in one pass, i.e. on the block size, so a dense passage can play
with lookahead at one block size and causally at another (block-size dependence of what the performer sees). There is no
test of the full-list case across block sizes.
Fix: size `origins` from the spec (`max_notes` plus the behind part) rather than the per-pass hint, and add a test that
every note-on of a pass keeps its origin at the largest block.

---

## RULE VIOLATIONS

### 12. Constants without a source in the string-loss design
`crates/lm-modeling/src/resonate/waveguide.rs:221-246` (`FUND_WEIGHT 8`, `RANK_WEIGHT 6`, `PARTIAL_WEIGHT 3`,
`EXT_PARTIAL_WEIGHT 0.3`, `LOW_FLOOR_SHARE 0.8`, `GUARD_MAX_NEPERS 3`, `HF_START_HZ 4000`, `FIT_FADE_*`) and
`loss.rs:162-192` (`RADIUS_MAX`, `C2`, `RESTARTS`, `FLOOR_WEIGHT 0.3`, `FLOOR_WEIGHTS [0.01, 0.1, 0.5]`, `GOOD_FIT 0.03`).
These are fit weights chosen so that the targets the test checks come out (fundamental 2.8 % etc.); no comment gives a
reason other than the outcome. The rule: no fitting physics constants to make a test pass. They are optimiser regularisation,
not physics, and could be defended as such, but then they must be documented as optimiser settings and the tests must not
be the thing that picked them (the commit message says exactly that they were picked to reach the stated errors).
Fix: separate "optimiser weights" (documented, with a sensitivity sweep showing the result is not knife-edged) from
physical parameters, and show the result holds for a held-out set of curves (not only the `curve()` of the test).

### 13. `HF_B2 = 6.25e-9` is a piano-string number applied to every string of every instrument
`waveguide.rs:246-250`, used by `extended_t60` in `design_loop_kind`, which every `Waveguide` user shares. The comment
cites Chaigne & Askenfelt 1994 ("eq. 5", "steel string value") plus Valette & Cuesta and Bank & Valimaki. I could not verify
here that 6.25e-9 s is the value in that paper (it is a piano-string loss term, in a model with a separate frequency-
independent term), nor that it is appropriate for a nickel-wound bass string, a nylon/gut string or a flatwound set. It also
changes the top of the band for every instrument built on `Waveguide` while the commit re-blessed only the six bass goldens
(other consumers of `design_loop_kind`, e.g. piano/guitar/other plugins, were not re-checked in this commit).
Fix: verify the citation (equation, units, which string), make `B2` a `StringSet` property (steel plain, nickel wound, flat,
nylon) with its own source or flagged `[guess]`, and run the golden/regression suites of every other `Waveguide` consumer.

### 14. A fixed-per-sample constant that is not rate-scaled in the voice pool
`crates/lm-plugin/src/instrument/mod.rs:67-68` `LEVEL_DECAY = 0.98` per sample ("half after about 35 samples"). The
voice-steal level is therefore a ~0.8 ms memory at 44.1 kHz and ~0.18 ms at 192 kHz, so which voice is stolen differs
by sample rate. (The commit fixed block-size dependence, but introduced a rate dependence.)
Fix: `LEVEL_DECAY = exp(-ln2 / (T_half * rate))` with a stated half-life in ms.

### 15. Block invariance by quantising control updates to a 32-frame grid
`lm-plugin/src/instrument/mod.rs` (`fresh` pieces): glide pitch, note-expression tuning and synced-LFO phase are updated
only at "fresh" piece starts (events or the 32-frame `GRID`, 16 frames in `GLIDE_GRID`), and held in between, which is how
the 05ab803bf sweep got bit-identity. The update period is a frame count, so a pitch glide or a MPE bend is a staircase of
0.7 ms steps at 44.1 kHz and 0.17 ms at 192 kHz; there is no interpolation inside the piece. Bit-identical across blocks,
but it makes the control rate a function of the sample rate and steps pitch (a zipper on a fast bend), against "continuous
controls glide without clicks" and "sample-rate independence".
Fix: interpolate the per-piece values linearly across the piece (the value at frame `abs` is a function of absolute time, so
still block-invariant), or set the grid in seconds.

### 16. The blend pot taper is an invented component
`crates/lm-modeling/src/pickup/circuit.rs:284-294`: `1 GOhm * (1-p)^4` in series with each pickup, with the comment "[guess:
the values of the pot]". A real balance pot is a ~250k element with a centre detent, never a gigohm series resistor; the
number exists to make "cut" silent. It is labeled, but it sits in the signal path as if it were a measurement, and the
nodal-solve test checks the code against a solver that uses the same law, so it proves implementation, not the pot.
Fix: model the balance control as the real circuit (dual-gang rheostat/shunt per the Ibanez schematic, source needed) or
flag the SR506 balance as `[guess]` in the model doc and the face's tooltip.

### 17. The face shows non-functional UI
`panels/baixo_lm.rs`: the performer section (profile, amount, ornaments) is drawn dimmed "until the performer is wired", and
unavailable models (upright, guitarron, siodoni) are listed "em breve". Schema v6 (`bass.rs`) persists three performer fields
that change nothing ("not wired to the sound yet"). The rule is that the face shows only real instrument knobs.
Fix: do not show or persist the performer fields until the performer is wired (add them with the schema version that wires
them); keep "em breve" models out of the model selector, or in a documented "coming" list that is not part of the face.

### 18. Pluck position is a continuous physical quantity exposed as a 3-way choice with guessed ends
`bass.rs:94-100` `pluck_position_value`: "bridge" 0.05 and "neck" 0.18 are `[guess]` (only "middle" is measured). Dragging
the pluck marker writes a choice field, and any choice change builds a new instrument off thread and crossfades
(`bass.rs` header), where `PrecisionChain::set_style` already takes the new `pluck_position` allocation-free. Either the
choice triggers a full rebuild for something the chain can set live (design debt) or it does not (then the doc is stale).
Fix: make `pluck_position` a real parameter (glided), keep named positions as presets of that value, and cite or flag the
end values.

---

## DESIGN DEBT

### 19. `DesignTable::for_params` builds while holding the global cache lock
`waveguide.rs:490-520`: `let mut cache = CACHE.lock()...; ... let t = Arc::new(Self::build(fs, p));` runs the multi-second
build (a thread scope over up to 8 threads) with the lock held, so two different string sets building concurrently
serialise, and so does a key that is already built (its lookup waits on the lock). The doc says "never from the audio
thread", which is respected today (the only callers are `PrecisionChain::try_build`, `precision.rs:721`, in the build
step), but a future caller that looks up a table from the audio side would block for seconds. Also `precision.rs:716` has a
second global `KEPT: Mutex<Vec<KeptSet>>` holding the same Arcs: two caches of the same tables (`RECENT` in waveguide.rs and
`KEPT` in precision.rs).
Fix: build outside the lock (insert a `OnceLock`/`Arc<Mutex<Option>>` slot under the lock, build outside), and keep one cache.

### 20. Loading state for a first build "about a tenth of a second"
`bass.rs` module doc: "a first build of a string set about a tenth of a second" while the doc of `KEPT` says "a table takes
seconds to design (all the keys a string can play, on every core)". These two statements in the same crate contradict; the
build is correctly off the audio thread with `session.building`, but I found no test that asserts the loading state is raised
and that the old instrument keeps sounding during a build of the longest case (6 strings, drop D, 192 kHz).
Fix: measure and state the build time per rate; add the test.

### 21. Two sources of truth for the knobs of each model (and an unverified order)
`BassModel::knobs()` (`precision.rs:204-217`, "in the order of the face") versus each drawing's `board().knobs`
(`instruments/*.rs`). For the SR506, `knobs()` says `volume, balance, bass, mid, treble` while the drawing places them
`volume, balance, treble, middle, bass` (`instruments/ibanez_sr506.rs:183`, "in the drawing's order", from the photo), and
the StingRay's drawing order is volume, treble, bass. So `knobs()` is not "the order of the face", and nothing reads the
order from it in the face (the panel iterates the board's knobs, `baixo_lm.rs:702`); the tests only compare sets. The order
for the real instruments (SR506: volume/balance/treble/mid/bass? mid-frequency switch of the EQB-IIIS not modelled) was
taken from drawings and is not verified against a manual.
Fix: one table (in the model preset) that has param, label, order and the verified source; the drawing takes positions
from it; remove `knobs()` order claims or generate it.

### 22. Almost every electrical and mechanical number of the new models is `[guess]`
Jazz, Jazz V, StingRay, Höfner, SR506: pickup positions, DCR/inductance/capacitance, preamp shelf/peak frequencies and
ranges (SR506: 40 Hz/500 Hz Q 0.7/8 kHz, +-12 dB, 4 V headroom), tone caps, body masses, bridge. They are labeled `[guess]`
in the sources (honest), so they are not a rule violation by themselves, but the shipped sound of five "models" is
Precision physics with guessed electrics. The user-facing names ("Jazz Bass '60s", "StingRay 1976", "Höfner 500/1", "SR506")
promise more than the data supports; the docs (`docs/baixo-lm-models.md`) should carry a per-model confidence table that
the face's tooltip can show. Markup nit: `ibanez_sr506.rs:14-15` has a malformed nested `**[...[guess]]**`.

### 23. Performer: every habit number is a guess; the file is 2337 lines
`fretted/bass.rs:56` "Every number is `[guess]`, to be tuned by ear", plus `TREMOLO_RATE`, `VIBRATO_*`, `PLUCK_POSITION`,
`MIDDLE_*`, `LIVE_*_MS`, `GHOST_*`, `LATE_SHIFT_MS`, `CHORD_EVALS 40_000` (work cap picked by hand). Labeled, accepted as
design, but there is no data source and no plan to replace them (public datasets, the user's measurements). Also `live_note_on`
hard-codes `beat_len: 1`, `bar_beats: 4` (`core/mod.rs:311-312`). `bass.rs` mixes planner, techniques, humaniser calls and
1000+ lines of tests in one file; split it.

### 24. Lookahead window is rebuilt from scratch every block
`lm-render/src/lookahead.rs:`fill``: for each block it walks every event in the ahead window (up to `MAX_VISITED` 32 768) and
the behind window, sorts both, and does it again 32 samples later at the smallest block. Bounded (good), but the cost scales
with `1 / block_size` and with event density, and the ahead window (1.5 s default, 4 s max) overlaps 99.9 % between blocks.
Fix: keep an incremental window (drop what passed, add what entered) with the same output, covered by the existing
equality test.

### 25. Stale docs and dead items
- `bass.rs` `ModelStatus` doc: "Only the Precision exists today" (six exist).
- `precision.rs:1436`: `TODO with the position policy`.
- `plugins-modeling` golden/`baixo-lm-plan.md:137` says the T60 fit is "within 8 %", the commit message and the measured
  numbers say 2.8 %.
- Module doc of `bass.rs` says the performer "is a later phase" while three performer rounds are committed (not wired).
- The documented process: commit 830a2c493 lands with a known failing test (`bass_rate_level`, slap +3.6 dB at 192 kHz,
  "being bisected"), so master has a red test; the commit should have carried the test as `#[ignore = "..."]` with a ticket
  or not been committed.

---

## NIT

- `loop_t60_rate` takes 370 s in release; split the long tests (rates x keys) or make them a nightly.
- `rail_read.rs:25-31`: `frac.min(3.0 / w)` clamps silently when `w * d >= pi`; add a `debug_assert` and a test of the
  clamp.
- `loss.rs` is 1204 lines with an in-file fit, optimiser and runtime filter; the runtime `LossFilter` belongs in its own
  module so the audio-thread part is reviewable alone.
- `exciter_pitch_change.rs:96`: `onset(y, _peak)` keeps a dead `_peak` parameter after the redefinition.
- `polarisation.rs` comment block at line 100 has a stale "bounds kept" description for a regenerated reference.

## What I checked and found sound

- Allocation/locking on the audio side: `rail_read::RailRead::read`, `LossFilter::tick`, the lookahead fill and the
  performer `feed`/`live_note_on` paths are fixed-array and allocation-free (the performer tests arm an allocation guard);
  `Mutex` uses are in build paths only (see finding 19 for the lock scope).
- Schema upgrades: `upgrade_1..5` in `bass.rs` are additive with defaults that keep the old sound, each has a fixture JSON
  (`tests/data/bass/fixtures/v1..v5`) and a test that the upgraded state equals the defaults.
- The block-size contract suite now includes 100 and 441 (`testing/suite.rs`), and the blend pot is checked against an
  independent nodal solve (`tests/bass.rs`).
- The loop T60 test, as run: rate spread 2.6 %, key step 2.6 %, curve distance 3.4-3.6 %, i.e. the loosened-looking
  `RATE_SPREAD` change is a real tightening (0.12 -> 0.03, `CURVE_DISTANCE` 0.42 -> 0.05/0.10) and not a loosening.
- `Canvas::composite` signed-offset fix (a09bb913f) is correct and bounded.
