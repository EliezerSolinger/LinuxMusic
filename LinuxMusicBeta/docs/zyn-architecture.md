# Zyn in Rust — architecture (phase Z0, 2026-12-14)

Companion of `docs/zyn-port-plan.md` (the user's decisions: layered screen, "inspired" fidelity, curated presets,
in parallel with Baixo LM). This document says how the ZynAddSubFX 2.4.4 design lands on the program's framework:
the state tree, the voice and part model, the real-time rules, what is kept, changed and dropped, and the defects of
the original that the port fixes. The DSP core (phase Z1) is the crate `crates/lm-zyn`, already written; its status
and the contract Z2 relies on are in section 8.

Sources read: `refs/zynaddsubfx/src` (Params/, Synth/, DSP/, Misc/Part, Misc/Microtonal, Params/Controller), and on our
side `lm-plugin` (`instrument/`, `element_instrument.rs`), `lm-state` (`schema.rs`), `lm-plugins-modeling/src/bass.rs`
(the model for schema versions and upgrades), `lm-dsp::fft`.

## 1. What a Zyn "instrument" is (the original)

One `.xiz` is one *instrument of a part*: up to 16 **kit items**; each item has a key range, a mute/enable and three
**engines** that may all be on at once, summed:

| engine | what it is | per-note cost | state to build before a note can play |
|---|---|---|---|
| **ADDsynth** | up to 8 voices; each voice = one oscillator (OscilGen wave table of 1024 points, *or* another voice's, *or* white/pink noise), unison of up to 50 sub-voices (detune spread, vibrato, phase inversion, stereo spread), its own amp/freq/filter envelopes and LFOs; FM/PM/ring-mod from another voice or an external oscillator; plus a global freq/amp/filter envelope + LFO set and the global filter | wave-table read, sample by sample, with per-voice per-sub-voice phase accumulators | a spectrum per oscillator (`OscilGen::prepare`) and per note `OscilGen::get` (IFFT) |
| **SUBsynth** | white noise through a bank of up to 64 harmonics × up to 5 cascaded band-pass filters, bandwidth and per-harmonic magnitudes; its own envelopes, filter | filters per sample | none (the filter bank is made at note on) |
| **PADsynth** | the harmonic profile (a spectrum with a bandwidth per harmonic) turned *once* into up to 64 long cyclic samples (2^14..2^18 points) with one big IFFT each, played back with interpolation | 1 wave-table read per note with the chosen sample | the samples: the expensive part (up to 64 IFFTs of 262,144 points) |

Around the engines: the **global** parts of each (volume, pan, velocity sensing, detune, fixed frequency, punch,
frequency/amplitude/filter envelopes, LFOs, the filter of category analog/state-variable/formant), the **part**
(volume, pan, key range, velocity sensing/offset, mono/poly/legato, portamento, key limit, up to 3 insert effects with
routing and bypass), the **controllers** (pitch wheel and its range, mod wheel, expression, volume/pan receive,
filter cutoff/Q, bandwidth, FM gain, resonance centre/bandwidth, sustain, portamento), the **microtonal** table and
the **master** (16 parts, 4 system effects, 8 insertion effects, bank, recorder, the I/O).

1,318 presets in 32 banks (`docs/zyn-presets-inventory.csv`): ADD 755, PAD 183, ADD+SUB 133, SUB 87, ADD+PAD 65,
SUB+PAD 50, all three 45; 1,255 of them use one kit item, 63 use more (42 two, 1 sixteen).

## 2. Mapping onto the program

* **One Zyn instrument is one LM instrument plugin, `zyn`** (descriptor `ID = "zyn"`, schema `plugin:zyn`). The
  16-part master is the DAW's tracks; each track that wants Zyn holds one instance. The master's system effects are
  the DAW's sends; its insertion effects are the plugin's own part inserts or the track's effects.
* Built as an `Instrument` over a `Synth` of `lm-plugin::instrument` (not an `ElementSynth`, which is for the physical
  models): the framework gives pitch and bend, mono/legato/glide, the voice pool with stealing, the piece grid
  (`GRID = 32`) and the 20 ms parameter glide. `Velocity::Timbre`: the synth reads the velocity itself
  (Zyn's velocity sensing functions per amplitude, filter and FM).
* `Synth::Voice` is **one note of the whole instrument**: for each kit item that matches the key, the engines'
  note objects (`AdNote`, `SubNote`, `PadNote`), pre-sized in the build for the largest configuration the state asks for
  (sum of the unison sizes, harmonics, stages): `Voice::clone_from` must not allocate (the adopt crossfade runs on
  the audio thread), so a voice is a fixed block of arrays (no `Vec` growth, no `Box` per note). Polyphony of the
  pool: the original's 60; the framework steals the quietest.
* `Synth::render(voice, freq, left, right)` renders one piece (≤ 32 frames) at one frequency; the voice steps its
  envelopes and LFOs once per piece (`dt = piece frames / sample rate`, the engine's grid, not the host's block) and
  every per-sample control (amplitude, pan, filter coefficients) is interpolated across the piece by the pieces
  of `lm-zyn` themselves. That is what makes the sound block-size invariant (V3).
* Note-offs: the release of Zyn is its envelopes' release segments (and `Penvsustain`); the voice says
  `OWN_ENVELOPES = true` (so the framework's generic sound shaping is off unless the project set it) and
  `RELEASE_FADE = false`; `finished()` is the amplitude envelope(s) done, with a short fade out at steal.
* Portamento: Zyn's has a time and a threshold test on the interval (`Controller::initportamento`); mapped to the
  framework's glide (time) with the original's `proportional`/threshold fields kept as plain parameters, evaluated
  by the synth before it reports the glide. Legato and mono: the framework's modes, with the Zyn quirks (legato
  keeps envelopes running, mono retriggers from the last pitch) reproduced where the framework allows, noted in the
  Z2 notes where it does not.
* Pitch bend range: the framework's `bendRange`; the Zyn `bendrange` of the controllers is the same thing in cents.
* **Microtonal: dropped.** The host hands the synth the frequency of each note already in the project's tuning
  (`TuningGrid`/scales), so a Zyn state has no scale. Zyn's `Pfixedfreq`/`PfixedfreqET` (a voice that does not follow
  the key, or follows it at a different number of cents per key: the "equal temperament" of a fixed-frequency voice)
  stay, as voice parameters: they are about the voice, not about the scale.

## 3. The parameter tree as our JSON state tree

Rules of the program that shape this (`lm-state`): a plugin's state is a tree of nodes validated by `NodeSchema`
(`Bool`, `Int{min,max}`, `Real{min,max}`, `Text`, `Choice(keys)`, `List(kind)`, `Object(type)`, `NoteMap`, `Any`,
`Resource`), **text keys are permanent, English snake_case**, each schema has a version and upgrade steps (`bass.rs`
has four: v1→v2 added fields with defaults that keep the old sound, v2→v3 added parameters...), defaults are frozen per
version, and automatable values are `ParamSpec`s (glided by the host), everything else is a field (changing a field
rebuilds the processor off the audio thread, which adopts the sounding one).

### 3.1 Integers stay integers

The original stores nearly every parameter as an integer 0..127 (a few as 0..255, ±64, or a float: LFO `freq`, the
detune shorts). **The tree keeps those integers as `Int` fields with the original's ranges.** Reasons: the 1,318
presets convert one to one and exactly (Z4), a state saved today means the same tomorrow regardless of how the maps
(`getdt`, `getq`, ...) are retuned, and `lm-zyn` implements the maps once, in `*Params::get_*`. The face shows real
units (ms, Hz, dB, cents) computed from them; it never stores them.

### 3.2 The tree

```
plugin:zyn   (version 1)
├─ name: text                       the preset's display name (informational)
├─ category: choice                 the curated category (Z4); informational
├─ author, comments: text           from the .xiz INFO
├─ part: object
│   ├─ volume, panning, velocity_sense, velocity_offset: int        ┐ ParamSpecs: volume, pan (automatable)
│   ├─ min_key, max_key, key_shift: int
│   ├─ mode: choice [poly, mono, legato]   (Ppolymode, Plegatomode)
│   ├─ key_limit: int  (0 = off)
│   ├─ portamento: object { enabled, time, time_stretch, threshold, threshold_type, proportional, prop_rate, prop_depth }
│   ├─ kit_mode: choice [off, multi, single]        (Pkitmode 0/1/2)
│   └─ drum_mode: bool                              (Pdrummode)
├─ controllers: object              the Zyn controller *depths* (the controllers themselves are our MIDI mapping)
│   ├─ bend_range (cents), modwheel_depth, modwheel_exponential, expression_receive, volume_receive,
│   │  panning_depth, filter_cutoff_depth, filter_q_depth, bandwidth_depth, bandwidth_exponential, fm_gain_depth,
│   │  resonance_center_depth, resonance_bandwidth_depth, sustain_receive, portamento_receive
├─ kit: list of 1..16 kit-item objects
│   └─ { enabled, name, mute, min_key, max_key, send_to_effect (part insert it feeds),
│        add: object | null, sub: object | null, pad: object | null }      (an engine absent = off)
├─ effects: list of ≤ 3 { kind: choice, preset: int, params: list<int 0..127> (up to 13), route: choice [next, out, both], bypass }
└─ macros: list of ≤ 8 { key, name, default, targets: list of { path: text, from, to, curve } }   (Z4/Z5: hand assigned)
```

Engine nodes (names English snake_case, ranges the original's; the exact key list is fixed when Z2/Z5 write the
schema, this is its shape):

```
add: { volume, panning, velocity_sense, stereo, detune, coarse_detune, detune_type: choice, bandwidth,
       punch: {strength,time,stretch,velocity_sense}, resonance: object (see below), 
       freq: { envelope: Env|null, lfo: Lfo|null }, amp: { envelope, lfo }, filter: { params: Filter, envelope, lfo, velocity_sense, velocity_function },
       voices: list of 8 Voice }
Voice: { enabled, delay, resonance_on: bool, oscillator: Oscil, external_oscillator: int (-1 = own),
         fm: { enabled, mode: choice [off, morph, ring, phase, frequency, pulse], voice: int, oscillator: Oscil|null,
               external: int, volume, volume_damp, velocity_sense, detune, coarse_detune, detune_type,
               freq_envelope, amp_envelope },
         type: choice [sound, noise_white, noise_pink, noise_spot]  (Type), filter_bypass, phase,
         fixed_freq, fixed_freq_et, detune..., unison: { size, frequency_spread, stereo_spread, vibrato, vibrato_speed, invert_phase },
         volume, volume_minus, panning, amp: {envelope, lfo, velocity_sense}, freq: {...}, filter: {...} }
sub: { volume, panning, stereo, bandwidth, bandwidth_scale, num_stages, magnitude_type: choice, start: choice,
       harmonics: list of 64 { magnitude, relative_bandwidth }, position: {...}, detune..., envelopes/lfo/filter as in add }
pad: { mode: choice [bandwidth, discrete, continuous], bandwidth, bandwidth_scale, harmonic_profile: {...},
       oscillator: Oscil, resonance: Resonance, harmonic_position: {...},
       quality: { sample_size, octaves, samples_per_octave, base_note, base_frequency_hint },
       volume, panning, stereo, detune..., punch, envelopes/lfo/filter as in add }
Oscil: { base_function, base_par, base_mod: {type, par1..3}, modulation: {type, par1..3},
         waveshaping: {function, drive}, filter: {type, par1, par2, before_waveshaping}, spectrum_adjust: {type, par},
         phase_random, amp_random: {type, power}, harmonic_shift, harmonic_shift_first,
         adaptive: {mode, power, base_frequency, par}, harmonic_magnitude_type,
         harmonics: list of 128 { magnitude, phase }  (stored sparse: the entries at 64/64 are omitted),
         custom_base: list of { cos, sin } | null   (base function 127: harmonic k at index k-1) }
Env:  { free_mode, points, sustain, stretch, forced_release, linear, a_dt, d_dt, r_dt, a_val, d_val, s_val, r_val,
        envelope_points: list of { dt, val } }   (== lm_zyn::EnvelopeParams)
Lfo:  { freq (real 0..1), intensity, start_phase, type, randomness, freq_random, delay, stretch, continuous }
Filter: { category, type, freq, q, stages, freq_track, gain, formant: { num, slowness, clearness, center, octaves,
          vowels: list of 6 { formants: list of 12 { freq, amp, q } }, sequence: list of ≤ 8, sequence_size,
          sequence_stretch, sequence_reversed } }
Resonance: { enabled, max_db, center_freq, octaves_freq, protect_fundamental, points: list of 256 int }
```

* **Large lists are stored compactly** (`harmonics`, `points`, sparse where the default is the neutral value) and
  validated by schema; the 256 resonance points and 128+128 harmonic values are the biggest, a few KB per oscillator,
  inside the inline text limit of the tree (`INLINE_MAX_BYTES`); a PAD never stores its samples (they are derived,
  section 4).
* **ParamSpecs** (automatable, glided by the host, in index order after the instrument functions' schema): `volume`,
  `pan`, `macro_1..macro_8` (0..1), and a curated set of live "performance" values that the Z4/Z5 face exposes
  (`cutoff`, `resonance`, `attack`, `release`, `brightness`, `movement`, ...). They are **offsets/overlays** on the
  tree's integers, applied by the synth at control rate (a macro moves target integers between `from` and `to`
  through its curve, then the same maps run). The rest of the tree (anything that changes a table, a unison layout
  or a voice count) is a field: changing it builds a new instrument off-thread.
* **Schema versions**: `plugin:zyn` starts at version 1 with *every* field above, because the converter (Z4) writes
  complete states. Later versions follow the `bass.rs` pattern: one `upgrade_N(Value) -> Result<Value>` per version,
  adding the new fields with the default that keeps the old sound (e.g. a new anti-alias switch defaults to what the
  saved project used). `choice` keys are permanent; a key is never renamed.
* Presets are JSON only (the user's rule): `zyn` presets are exactly such trees plus the macro table; the
  `.xiz` reader exists only in the converter tool (Z4) and is not part of the program.

## 4. Real-time rules for the engines

The program's rules (`interfaces.md`, the plan): no allocation on the audio thread, nothing blocking, block-size
invariant, continuous parameters glide, subnormals flushed, non-finite → 0, anything that may take more than 200 ms
runs off the main *and* audio threads with an explicit loading state and never shows a half-loaded instrument.

**What is built, where**

| thing | built by | when | publishes |
|---|---|---|---|
| `OscilGen::prepare` (the spectrum of an oscillator: a few 1024-point FFTs, tens of µs) | the build thread | state change touching an `Oscil`/`Resonance` | into the next `ToneBank` |
| per-note tables (`OscilGen::get`: nyquist cut, adaptive remap, randomness, resonance, IFFT) | **the build thread, in advance** into a `ToneBank` (a table per voice per key for the keys of the kit item's range; K random variants when phase or amplitude randomness is on; 1024 floats each) | with the instrument build | `Arc<ToneBank>` held by the synth |
| PADsynth samples (up to 64 × IFFT of 2^14..2^18 points, then RMS-normalised; seconds in the worst case) | a **PAD build thread** with progress | state change touching `pad`, or first load | an `Arc<PadBank>`; **only complete banks are swapped in** |
| SUB filter bank layout (band edges, gains, bandwidths per harmonic) | the build thread | any change in `sub` | a small `Arc<SubLayout>`; the per-note filters live in the voice |
| filters, envelopes, LFOs, unison state | the voice, pre-sized | note on | nothing (`lm-zyn` types are `Copy`/`Clone` without allocation, except the formant filter whose `Vec`s are sized at the build) |

* **Swap is atomic and never half-loaded.** A changed field builds a *whole new* processor off-thread (the program's
  `session.building` operation is the loading state, the same as Baixo LM's `build`); the old instrument keeps
  sounding until the new one is complete and then adopts its notes (`Synth::adopt`, crossfaded by the framework). A
  PAD edit that takes seconds does not stall the face: the face shows the loading state of the operation; the user
  can keep playing the old sound. For a small edit (an oscillator harmonic while a note is held) the build is a few
  milliseconds: it is *the same path*, there is no second "fast" path to get wrong.
* **Tables are immutable and shared** (`Arc<[f32]>`); a voice holds an `Arc` clone taken at note on. Dropping the
  last `Arc` on the audio thread would free memory there: the swap goes through `rtrb` (retired banks are sent
  back to the build thread to drop), the same lock-free pattern the program already allows (`rtrb`, `triple_buffer`).
* **Whether to render tables ahead or at note on is a measurement.** `OscilGen::get` is one IFFT of 1024 points (~10 µs)
  with all buffers preallocated; Z2 measures it. If a chord of eight notes × eight voices fits the block budget, per-note
  `get` on the audio thread is acceptable (the code is allocation-free for that purpose) and the bank shrinks to the
  spectra; if not, the bank is the answer. Either way, the *build* cost stays under the 200 ms rule only because of
  the loading state, and a bank of all 128 keys × 8 voices × 4 variants is ~1,000 IFFTs (~15 ms) plus memory
  (≤ 16 MB, less with the key range of the item).
* **Per sample**: no `libm` calls that are not already in the control path, no `Vec` growth, no locks, no
  `Box::new`. Wave-table reads use the framework's interpolation (cubic, `lm_dsp::math::hermite`) in place of the
  original's linear one (aliasing, section 7).
* **Denormals and non-finite**: every recursive state (filters, FM feedback, unison delay) flushes below 1e-20 and
  clears non-finite values on its control grid (`lm-zyn` does this); the engines clear the output per piece.
* **Determinism**: all dice come from the note's/voice's own `lm_zyn::Rng` seeded from the node's `lm_render::Rng`
  and the note id; no global generator (the original's `RND`/`prng` are process-wide, so two instances disturbed each
  other). Same project + same notes → same samples, on any machine (`libm`, no fast-math).
* **Block-size invariance** comes from three pieces: the control grid (envelopes, LFOs, voice parameters step every
  `GRID = 32` frames of the absolute timeline), the filters' own 16-sample grid counted from their first sample, and
  the delay-line unison's update counter. A test in each piece renders the same input in blocks of 16, 32, 100, 256,
  441, 1024 and compares bit for bit.

## 5. What we keep, change, drop

**Keep** (the architecture and the sound)
* The three engines and their parameters, the voice structure of ADDsynth (8 voices, FM/PM/ring modulation sources,
  unison, noise voices), SUBsynth's filter bank, PADsynth's profile → spectrum → sample.
* OscilGen in full: 15 base functions with parameter and modulation, harmonics with magnitude and phase, the 13
  harmonic filters, 14 waveshapers, spectrum adjust, modulation, harmonic shift, adaptive harmonics, phase and
  amplitude randomness, and the **resonance** curve.
* The envelope model (ADSR/ASR in simple mode, up to 40 free points with sustain point, forced release, stretch),
  the LFO model (7 shapes, randomness, delay, continuous, stretch), the three filters (analog biquads types 0..8,
  state variable, formant with vowel sequence), the velocity sensing functions, the detune types, punch.
* The integer parameterisation and the maps; the dB knob of the peak/shelf filters *as it is* (see section 7: it
  acts twice as strongly as its label; the presets are voiced on it).
* Presets' sound: converted exactly, rendered, judged per family (level, spectrum envelope, decay) against the original.

**Change**
* **Controllers → our MIDI mapping.** The program maps *everything* (I-21): CCs, pitch bend, aftertouch, NRPN-like
  mapping, with feedback. Zyn's controller *table* (which CC does what) is not kept; its **depths and receive flags**
  are (the `controllers` object). `bend_range` is the framework's. Mod wheel, expression, filter cutoff/Q, bandwidth,
  FM gain, resonance centre/bandwidth, portamento on/off, sustain are *parameters* in the plugin (automatable
  and mappable), default-mapped to the General MIDI controllers the original used so a MIDI keyboard behaves as
  before.
* **Per-buffer → per-piece stepping** (section 4): envelopes, LFOs, filter coefficients and amplitude interpolation
  no longer depend on the host's block size.
* **Wave-table read: cubic interpolation and band-limiting by nyquist-cut tables** instead of linear reads of
  1024-point tables (the original's `get` cuts harmonics at the note's Nyquist only at note on, so pitch bends and
  glides upward alias, and FM'd voices alias freely): Z2 oversamples the FM voices (2×) and cuts the harmonics at
  the highest frequency the note can reach (bend range + LFO + envelope).
* **Smoothing everywhere a parameter reaches a voice mid-note** (see defects, "zipper").
* **Unison** of an ADD voice and the delay-line `Unison` of the reverb keep their parameters; the vibrato LFO of the
  sub-voices is stepped in seconds, not per buffer.
* **Effects** live in the plugin as the part's ≤ 3 inserts, ported in Z3 (reverb, echo, chorus, phaser, alienwah,
  distortion, EQ, dynamic filter) on `lm-dsp` building blocks where they exist, with oversampling on the distortion.
* **Presets**: JSON, curated (Z4), each with its macros.

**Drop**
* Nio and everything of I/O: OSS/ALSA/JACK/PortAudio/WinMM backends, MIDI input threads, the null engine, the
  recorder (WAV writer), `Dump`, LASH; `Config`.
* The FLTK UI (the face is ours: layers, simple + editor, Z5), `PresetsStore` clipboard/"copy/paste preset of a
  section" (the editor has ordinary copy/paste of tree nodes), the bank manager (`Bank`: the preset browser reads
  our JSON library), the `XMLwrapper` (only in the converter tool).
* **Microtonal** (section 2).
* The **master**: 16 parts (the DAW's tracks), the system effects (sends), master volume/keyshift/mute (the track's),
  the insertion effects' routing to parts (an effect on a track), part "receive channel" (the track's).
* NRPN/RPN data entry (`setparameternumber`, `getnrpn`): the MIDI mapping covers it (any CC/NRPN can be mapped to any
  parameter).
* Dummy synth endpoints for UI reads (spectrum display of the engine, `getspectrum`/`getprofile` for drawing) stay
  as *editor-only* helpers off the audio thread; they are not part of the render path.

## 6. Z2–Z5 interfaces `lm-zyn` gives (and expects)

* `EnvelopeParams` / `Envelope::new(&params, note_hz)` + `out(dt)` / `out_db(dt)` (amplitude as linear gain from a dB
  envelope), `release()`, `finished()`. `dt` is the piece length in seconds.
* `LfoParams` / `Lfo::new(&params, note_hz, part_time_s, seed)` + `out(dt)` / `amp_out(dt)`.
* `FilterParams` + `Filter::new(&params, sr)` (analog / state variable / formant) + `set_freq_and_q(hz, q)` per piece
  (the target; smoothed inside) + `process(&mut [f32])` for any slice length; `FilterParams::get_freq()`, `get_q()`,
  `get_freq_tracking(note_hz)`, `get_gain()`, `real_freq()` are the maps; the engine computes
  `real_freq(get_freq() + tracking + velocity + envelope + lfo + cutoff controller)` once per piece.
* `OscilParams` / `OscilGen::new(size, sr)`, `prepare(&params)` (build thread), `get(&mut table, hz, Some(&resonance),
  &mut rng) -> start position`, `set_ad_vs_pad(true)` for PAD (the output is the harmonic magnitudes).
* `Resonance`, `wave_shape`, `UnisonVoices::new(&UnisonParams, &mut rng)` + `update(dt, relbw)` + `ratio(k)`
  + `inverted(k)`, and `Unison` (delay line) for the reverb.
* Not in Z1 and needed by Z2: the ADD/SUB/PAD note logic itself; the velocity sensing function
  (`VelF`/`ScaleVelocity`), `getdetune` (coarse/fine/type to cents), the PAD profile/spectrum generators
  (`generatespectrum_bandwidthMode`, `_otherModes`, `getprofile`), the harmonic positions of PAD, the SUB
  harmonics' band layout, the punch, the stereo/pan laws (`ADnote` uses `1 - pan` linear law; keep with a note).

## 7. Known defects of the original, and what the port does

"Inspired" fidelity: presets must sound like themselves; defects below change the sound only where it was wrong.

**Found while porting the DSP core (fixed in `lm-zyn`, each has a test)**
1. **Block-size dependence.** Envelopes, LFOs, filter coefficients and formant gliding all stepped once per audio
   buffer (`synth->buffersize`), so a 64-sample and a 1024-sample host gave different envelope times at the
   edges, different LFO speeds when `incx` saturated, and different filter smoothing. Fixed: steps are in seconds on
   the engine's fixed grid, filters recompute on their own 16-sample grid.
2. **Filter zipper / bad interpolation.** `AnalogFilter` and `SVFilter` recomputed coefficients per buffer, crossfaded
   old/new only when the frequency changed more than 3×, and `SVFilter`'s crossfade ran the *same* state twice over
   the buffer (the "old" branch was not the old filter). Fixed: frequency (log domain) and Q smoothed toward their target
   at 2 ms, coefficients on the grid.
3. **LFO triangle spikes.** The triangle returned −3 at the exact phases 0.25 and 0.75 (both comparisons strict) and
   up to −5 after the frequency LFO's start-phase shift (−0.25) left the phase negative. Fixed (wrap, `<` on one side).
4. **Forced release applied the stretch twice** (`envdt` already includes the stretch, the code multiplies again), so
   a pitch-stretched envelope released faster than it was drawn. Fixed.
5. **Formant filter froze before reaching its target** (it stopped updating when the input moved less than 0.001), and
   its slowness was per buffer. Fixed (keeps gliding; per second). Its default vowel table was random (`RND`) so a
   default state was not reproducible: now a fixed pattern.
6. **Allocation on the audio path and process-wide dice.** `OscilGen::get`/`prepare` `new[]`'d arrays per call
   (adaptive harmonics, modulation) and used one global generator (`prng`/`sprng`, saved and restored around the amplitude
   randomness). Fixed: preallocated buffers, per-object `Rng`.
7. **Denormals.** No flushing in any recursive state (biquads, SVF, delay lines, the reverb's feedback). Fixed in
   `lm-zyn`; effects in Z3.
8. **Unison delay line** printed "BUG" and clamped when a tap could reach past the line; the relative amplitude goes up to 2×
   the nominal. Fixed: clamped to the line length, no printing.
9. **`LFOParams::time` is a static shared by every LFO of every part** (and each `LFOParams` constructor resets it to 0),
   so the "continuous" LFO phase of all instruments was tied together. Fixed: the part's time is an argument.

**Known and to be fixed in Z2/Z3 (read from the source, not yet implemented)**
10. **Wave-table aliasing**: linear interpolation of a 1024-point table (≈ −40 dB image at high notes), harmonics
    cut at the note-on Nyquist only (bend/glide/vibrato/FM go past it), FM voices at the base rate. Z2: cubic reads,
    cut at the highest reachable frequency, 2× oversampled FM.
11. **Zipper in per-buffer controls**: amplitude and pan were linearly interpolated only across the buffer when changed by
    more than a threshold (`ABOVE_AMPLITUDE_THRESHOLD`), and filter cutoff/Q per buffer. Z2: per-piece interpolation
    of every control.
12. **Note-on clicks** (to verify with renders in Z2): oscillator phases start at random positions (`oscposhi`) without a
    start fade; a 0 ms attack or release segment cuts. Z2: a 1–2 ms start ramp and release floor
    (kept when the envelope is longer; the instrument framework's `release_ms` supplies the floor).
13. **PADsynth samples are plain cyclic tables read with linear/cubic interpolation over a copy of the first five
    samples** (`extra_samples`) and one random phase per harmonic per sample; with 2^14..2^18 points and up to 64 of them
    the memory is large and every edit rebuilds all. Z2: build once off-thread, read cyclically with the framework's
    interpolation, keep the RMS normalisation (the presets' level depends on it), measure memory per quality setting.
14. **Distortion and the shaper effects alias** with no oversampling; chorus/phaser LFOs run per buffer. Z3.
15. **`AnalogFilter` peak/shelf dB knob acts at twice its label** (decision 2026-12-14: kept, but **the face must show the real value**: the knob is labelled with the actual gain in dB, `2 x` the stored dial, and the SV cutoff with the actual Hz, about `0.64 x` the dial's nominal frequency, never the original's misleading label) (`gain = 10^(dB/20)` is fed as the cookbook's `A`
    which is `10^(dB/40)`): *kept*, because the presets are voiced on it; the face shows the actual effect
    (`2 × dial`). Decision to revisit only with the user.
16. **`SVFilter` cutoff law** `f = 4 fc / sr` puts the real cutoff at ≈ 0.64 of the dial: kept for the same reason.
17. **Unison spread comment vs arithmetic**: the code normalises to ±0.5 (not ±1) of the spread; two-voice unison is
    ±spread/2 as well. Consistent, kept; the face labels the *total* width.

## 8. Z1 status (the crate `crates/lm-zyn`)

Implemented and tested (`cargo test -p lm-zyn`, 57 tests): `Envelope`/`EnvelopeParams` (all five modes, simple and
free mode, sustain, forced release, stretch, dB form), `Lfo`/`LfoParams`, `AnalogFilter` (types 0..8, 1–5 stages),
`SvFilter`, `FormantFilter`, `Filter` (category dispatch + the parameter maps), `UnisonVoices` (detune spread, vibrato,
phase inversion), `Unison` (delay-line), `OscilGen`/`OscilParams` (15 base functions, harmonics with phases, 13
harmonic filters, 14 waveshapers, spectrum adjust, modulation, harmonic shift, adaptive harmonics with post
process, phase/amplitude randomness, nyquist cut, AD and PAD modes, custom base function), `Resonance`.
Not ported (editor-only): `convert2sine`, `getspectrum` (use `OscilGen::spectrum`), resonance `getfreqresponse` is
`Resonance::response`.

`f32`, `libm` for transcendentals, `lm_dsp::fft::RealFft` (FFTW-compatible unnormalised r2c/c2r) for the spectra,
`unsafe` forbidden, nothing allocates after construction, the per-piece types are `Clone` for the voice pool.
Tests per piece: envelope shapes and times (the dt law, ADSR timings, dB decay midpoint, forced release, stretch
octave halving, the frequency/filter/bandwidth units), LFO frequency law and shapes and ranges and no spikes and
deterministic/continuous, filter responses against the cookbook (−3 dB at fc, 12 dB/oct, Q at fc, notch depth,
peak/shelf gains) and rendered vs `response()`, block-size invariance by bit-exact comparison for 16..8192, unison
spread edges / symmetry / vibrato bounds / invert patterns / delay-line invariance, OscilGen spectra of the square
(1/k odd), triangle (1/k²), saw (1/k) and the others finite with equal RMS after normalisation, harmonics
magnitude/phase/polarity/dB types, filter, waveshaper, modulation, shift, adaptive harmonics (identity at the base
frequency, octave pull-down), Nyquist cut, randomness determinism, resonance colouring, PAD mode, custom base.

## 9. Z2 status: the engines (`kit`, `add`, `sub`, `pad_note`, `pad`, `note`, `xiz`, `params`, `util`)

**API.** `Instrument` (typed kit, `params.rs`, defaults component by component as the original) is read from the
`xiz2json` tree by `xiz::read_instrument`. `Built::build(&instrument, &customs, sample_rate, seed, &key_hz, progress)`
runs on the **build thread** and makes everything immutable (the ADD tables for the 128 keys, the PAD banks as
`Arc<PadBank>`); the result is shared. `Note::new(&built)` pre-sizes a note (all `Vec`s, filters, envelopes);
`Note::start(&built, key, hz, velocity, seed, time_s)`, `render(&built, freq_now, &Controls, left, right)` (any block
length, overwrites), `release()`, `finished()` do not allocate (tested under `assert_no_alloc`, including start,
release and restart). A note is given `&Built`, never an `Arc`, so the audio thread never drops the last reference; the
framework's adopt crossfade plays old notes against the old `Built`. `Controls` carries the live controllers
(mod wheel, cutoff offset, Q, bandwidth, FM amount). Z5 wraps this in `lm_plugin::Synth`.

**ToneBank decision (measured, release build, Apple silicon).** `OscilGen::get` is 7-8 us per table; a rich preset
needs up to 16 per note (8 voices + modulators), 130 us at note start and about 1 ms for an 8-note chord: too much
for a 64-frame block (1.3 ms). So the tables are made **at build for all 128 keys** (rich instrument: 9.7 ms, 4 random
variants only where phase/amplitude randomness is on) and a note only picks one: note start is a handful of
assignments. PAD builds: default quality (2^17 points x 8 samples) 15 ms; the largest quality the dial allows
(2^21 x 64) 2 s and 512 MB; the biggest of the 385 PAD presets is 33 MB (`samplesize 6, 8 samples`), so a build is
well under a second for every shipped preset, but it always runs on the build thread with the loading state.

**Fixed in Z2** (defects 10-12 of section 7): cubic wave-table reads; tables cut at 1.5x the nominal frequency (bend,
glide, vibrato, unison; the original cut at the note-on frequency only); every control interpolated linearly across the
32-sample control step (no per-buffer thresholds, no special 10-sample ramp); a ~1.5 ms raised-cosine fade-in on every
voice and a one-step fade-out when an envelope ends. Also fixed: noise is counter-based (the same for any block size),
negative FM offsets wrap (the original masked a negative index), the voice filters use `set_freq_and_q` for every
category (the original's `setfreq` on a formant filter took Hz as a position). **Not done:** 2x oversampling of FM
voices (aliasing of strong FM remains; FM presets rendered here are level and finite, not alias-free).

**New defect found.** 18. *ADnote's pan law*: the original weights the **left** channel with `PPanning / 128` and the
right with `1 - PPanning / 128` (voice and global), so a knob to the right pans left. The port uses the conventional
direction (higher is right). Assumption from reading the code, not from listening to the original: revisit if the
curated presets' stereo images need to match.

**Verified by tests** (`tests/engines.rs`, in-crate tests): pitch of ADD within 2.5 cents over 7 octaves, detune,
fixed frequency, SUB within 12 cents, PAD (discrete mode) within 4 cents; velocity curves (linear at 64, flat at 127,
steeper below, flatter above, SUB likewise); **bit-identical renders for blocks of 1, 32, 100, 256, 441, 1024 and
24,000** for all three engines together and each alone (rich preset with unison, FM of every kind, noise voices,
LFOs, resonance, punch, delays, voice and global filters of the three categories); a note's end and release without
jumps; start without a click; no allocation in start/render/release; no inharmonic energy on a high saw; four real
presets (two basses, FM brass, choir pad) finite, non-silent, RMS 0.03-0.13, peak below 0.65.

## 10. Follow-ups of Z2 and the effects (Z3)

**Pan mirroring (decision 2026-12-14).** 2.4.4 weights the left channel with the stored panning (confirmed in
`ADnote.cpp`). The engines pan the conventional way (higher is right), and `xiz::read_instrument` maps every stored
panning of the engines (global, per voice, SUB, PAD) to `128 - P` (0 stays random, 64 stays centre), so a converted
preset keeps its stereo image (test: voice 100 renders left, 28 right, global 100 left, ratio L/R = 100/28). SUB's
original uses `P/127` rather than `P/128`: a difference of under 1% of the gain. **The effects' pan needs no
mirroring**: `Effect::setpanning` uses `cos(t pi/2)` for the left and `cos((1-t) pi/2)` for the right, so higher is
already right there; the effects' pans are stored and used as they are.

**FM oversampling.** Phase- and frequency-modulated voices (modes 3 and 4) run at 2x the rate and come back through
a 47-tap Kaiser halfband decimator (70 dB stopband, passband to 19 kHz; `halfband.rs`), switch
`AddParams::fm_oversample` (default on). Morph and ring modulation are not oversampled (an amplitude blend and a
product of two band-limited tables). The modulating voice's output, at the base rate, reaches the carrier two
samples late and by a 4-point Hermite curve at the half-way points (linear interpolation put a -25 dB error into a
strong modulation). Measured on a 1.3 kHz carrier with a modulation index of about 13: energy off the harmonic
series below 19 kHz goes from +2.1 dB (base rate) to -73 dB relative to the harmonic energy. The decimator's
transition band (19 to 29 kHz at the doubled rate) is the one place where what folds back is only attenuated, so
the measurement stops at 19 kHz. Frequency modulation (mode 4) integrates its modulator, and the integral's tiny DC
drifts the carrier off the harmonic series, so the floor is measured on phase modulation; mode 4 is checked
for finiteness and block invariance.

## 11. Z3 status: the effects (`fx/`)

All eight effects of the original are in (`EffectParams::from_preset` carries the original's preset tables, 59 of
them, and the integers of `changepar` are the stored parameters; `xiz::read_effects` reads the three insert slots
of a converted preset): reverb (Freeverb tunings, the three types, the 50-voice `Unison` detuner of the bandwidth type,
sample-rate adjusted), echo, chorus, phaser (normal and analog JFET model, barber pole), alienwah, distortion, EQ
(8 bands), dynamic filter (any filter category), and `EffectChain` (the part's three inserts with the original's
routing 0 to the next, 1 to the output, 2 both: the wet part to the next slot and the dry to the output).

What is different from the original, each a defect fixed:
* **Block-size invariance**: LFOs, filter targets and interpolation moved from per-buffer to a 16-sample grid
  counted by the effect (the dynamic filter's second smoothing stage and the reverb's `Unison` period (it was
  `buffersize/4 + 1`) too). Every test renders in blocks of 1, 16, 32, 100, 441 and 1024 and compares bit for bit,
  for all 59 presets.
* **Parameters glide**: volume, pan, cross-over, feedback, damping, depth, width, delay, phase, drive, level, the
  reverb's comb feedbacks and damping, the EQ's gain (`AnalogFilter` now smooths its gain target too) all move on a
  10 ms one-pole on the grid; the echo keeps its own sample-wise delay glide; the filters smooth themselves.
* **Distortion aliasing**: the waveshaper runs at 2x (halfband interpolator and decimator, the filters of the
  original around it): a 3.1 kHz sine into the arctangent drops from -29 dB to -61 dB of off-harmonic energy.
* **Denormals** flushed in every feedback path; the effects' LFO triangle (strict comparisons: -4 at phase 0) fixed;
  the phaser's analog high-pass state (a local zeroed every buffer in the original) kept between calls; the
  alienwah's delay (samples of a 44.1 kHz) scaled to the sample rate.
* **Kept as is**: the reverb's right-channel comb and all-pass offset starts at the second right line (`i > REV_COMBS`),
  the chorus reads one sample further back than its delay, the flange mode that sets the delay to 0.
* **No allocation while running** (tested under `assert_no_alloc`, including live `set_par`). Parameters that change
  a size (reverb type, room size and initial delay, alienwah delay, the EQ's stages) are *structural*:
  `Effect::set_par` answers `false` and the owner builds a new `Effect` (the framework's adopt crossfade); the rest take
  effect live.

## 12. Z5a status: the plugin without the face (`crates/lm-plugins-zyn`)

**Registration.** `zyn` is an instrument plugin (`Velocity::Timbre`, `OWN_ENVELOPES`, 32 voices) registered in
`lm_session::internal_descriptors`, in the browser under *Synths > Additive, subtractive and PAD* with its
description, named "ZynAddSubFX" in `lm-gui`'s name table (the user's choice) and translated in `pt-BR/plugins.txt`; `lm_port::envelopes` lists
it among the instruments with envelopes of their own.

**State (`plugin:zyn`, version 1, 2 with the instrument functions).** Root fields: `name`, `kit_mode`
(`off`/`multi`/`single`), `velocity_sense`, `velocity_offset`, `items` (up to 16 `plugin:zyn.item`: `enabled`,
`name`, `muted`, `min_key`, `max_key`, and `add`/`sub`/`pad` engines or null), `effects` (three
`plugin:zyn.effect`: `kind`, `preset`, `route`, `bypass`, `par` (64 integers), `filter`), `macros`, and the instrument
functions' (`voiceMode` poly/mono/legato, glide, pitch, bend range, the optional sound shaping). Nested node types
(`env`, `lfo`, `filter`, `resonance`, `oscil`, `global`, `voice`, `add`, `sub`, `profile`, `quality`, `pad`)
carry every number of `lm-zyn`'s typed parameters with the original's 0..127 meaning; a few families are `Choice`
fields (kit mode, effect kind, filter category, PAD mode, FM mode, voice kind, LFO shape, macro curve), the rest of the
named families stay integers the face will name. One table per type (`tree.rs`) makes the schema, both conversions and
the path reflection, so they cannot disagree. The default state is the original's default instrument (one sine voice)
and weighs 650 KB of JSON (every envelope of the eight voices is written): compacting is a later step with an upgrade.
Custom base functions (`custom_base`, cos/sin pairs) are stored in the oscillator.
**Parameters (automatable):** `volume` (0..127, 96), `pan` (64), `macro_1..8` (0..1, 0.5), `filter_cutoff` (octaves),
`filter_q`, `bandwidth`, `fm_amount`, `modwheel` (multipliers), then the instrument functions'. The controllers are
the program's own MIDI mapping (any CC onto any of these); bend, sustain, all-notes-off are the framework's.

**Macros.** `macros[n].targets` are `(path, from, to, curve)`: a path such as `items.0.add.global.filter.freq` or
`items.0.add.voices.2.amp_env.a_dt` names a parameter of the built patch; the macro at its neutral 0.5 leaves the patch
as authored, anywhere else it moves the target by `(to - from) * (curve(m) - curve(0.5))`, clamped to the field's
range. Applied live on the audio thread without allocating (values live in the `Built` the voices read each control
step: envelopes' times act on the next note, filters and levels at once). Targets that change a wave table (oscillator
harmonics, resonance, PAD) are not live; a path that does not exist is ignored at build.

**Build and change.** `build` decodes the tree, builds every item apart (so each item's custom base functions belong to
it), clamps a PAD that would take more than 96 MB (lowers its sample size), and makes the processor: the host's build
operation is the loading state, and the old sound plays until the new one is complete. A changed state is adopted by
the framework (notes crossfade through `ghost` voices copied with an allocation-free `clone_from`: `lm-zyn`'s note
types implement `Clone` by copying field by field into the existing buffers).

**Effects crossfade (`processor.rs`).** The part's three inserts run after the voices in `ZynProcessor`. A change
of effects is handled at adoption: identical effects, or the same kinds with only live parameters different, move
the old chain over (tails kept, the parameters glide); anything structural (another kind, the reverb's type, room size
or initial delay, the alienwah's delay, the EQ's stages, the dynamic filter's filter) builds a new chain whose *input*
fades in over 60 ms, while the old chain becomes a ghost whose input fades out over the same time and which goes on
running, its tail at its natural decay, until it is quiet (under -90 dB for 100 ms; at the latest 10 s after its input
closed, when it fades out over 60 ms). At most two ghosts: a third displaces the oldest, which fades out over 60 ms.
The dry signal is shared by the input gains (their sum is 1), so it is neither doubled nor dipped. Nothing is
allocated or freed on the audio thread (chains move with `Option::take`; finished ghosts are parked until their
processor is dropped off-thread).

**Tests.** The generated contract suite (block sizes, adopt for every field, random states, parameter sweeps and
glide, sample rates, 30-minute tuning, ports, the allocation trap, frozen defaults, a v1 fixture) passes; `tests/zyn.rs`
adds goldens (the default and three converted presets: bass, choir pad, flute) with a hash and a 16-band spectral
fingerprint (re-bless with `LM_BLESS=1`), five converted presets playing under the trap at a sane level, a key-split
preset (two items, muting one silences exactly its keys), macros (neutral, moves, bad path, live under the trap),
mono/legato/poly and the glide, the crossfade of a structural effect change (no click, the tail fades over the 60 ms),
three changes in a row, and a live effect parameter.
