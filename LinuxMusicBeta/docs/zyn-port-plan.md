# ZynAddSubFX in Rust — plan (decided 2026-12-14)

The source studied is ZynAddSubFX 2.4.4 (the copy LMMS vendored), kept locally in
`/Users/castrot1/Desktop/LinuxMusic/refs/zynaddsubfx` (ignored by git; GPL-2+, same licence family as ours).
About 22,700 lines of DSP C++, three engines, 8 effects, 1,318 `.xiz` presets in 32 banks.

## The user's decisions
- **Screen: layers.** A simple face (preset browser + 6–8 macro knobs per preset: brightness, attack, body,
  movement, …) and an "Editar" button that opens the full editor, reorganised in tabs: ADD, SUB, PAD, envelopes,
  LFOs, effects. Native look, friendlier than the original's FLTK windows.
- **Fidelity: inspired.** Same architecture and the presets must sound like themselves, but we are free to change
  the sound where it improves (aliasing, denormals, clicks, zipper, block dependence). No sample-exact A/B gate;
  a perceptual check per preset family (level, spectrum envelope, decay) against the original renders instead.
- **Presets: curated.** Convert all to JSON (presets only in JSON) to evaluate, ship a curated selection (a few
  hundred), each with hand-assigned macros; names and categories revised.
- **Timing: now, in parallel** with Baixo LM.

## Phases
- **Z0 — study + architecture** (`docs/zyn-architecture.md`): parameter tree → our JSON state tree; voice and
  part model on our instrument framework (`lm-plugin` instrument, glide grid, block-size invariance); the
  real-time rules (no allocation on the audio thread: PADsynth wavetables and OscilGen spectra built off-thread,
  swapped atomically, with an explicit loading state per the 200 ms rule); what we keep, change, drop
  (microtonal → our TuningGrid; kits; NRPN/controllers → our MIDI mapping; Nio/UI dropped).
- **Z1 — DSP core** in `lm-dsp` or a new `lm-zyn` crate: envelopes, LFOs, the three filters (Analog, SV,
  Formant), Unison, OscilGen (base functions, harmonic filter, waveshaping, modulation), Resonance.
- **Z2 — engines**: ADDsynth (voices, FM/PM/ring between voices, unison), SUBsynth (bandpass bank), PADsynth
  (wavetable build off-thread).
- **Z3 — effects**: reverb, echo, chorus, phaser, alienwah, distortion, EQ, dynamic filter (part inserts).
- **Z4 — `.xiz` → JSON converter**, render every preset, curation list with notes, macros per category.
- **Z5 — plugin** `zyn` (contract suite, schema, upgrades) + the layered face (simple + editor).

## Rules
Block-size invariance (32/64/100/256/441/1024), continuous params glide, no allocation in render, subnormals
flushed, non-finite → 0. Agents: Haiku by default, Sonnet for judgment-heavy pieces; never Opus.
