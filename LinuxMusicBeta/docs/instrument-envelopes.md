# The instrument's "Envelope and filter" section

Decision: the generic tab "Envelopes and filter" (the legacy `InstrumentSoundShaping`: per-note volume, cutoff and
resonance envelopes with LFOs, and a filter, applied to each voice after the instrument) is **gone as a tab**. It is a
section "Envelope and filter" of the Instrument tab, under the instrument's panel, **only for instruments that have no
envelopes of their own**. No double envelopes, one place to look.

## The chain (as found)

- State: the instrument's own node (`track.instrument.state`): parameters `vol*`, `cut*`, `res*` (predelay, attack,
  hold, decay, sustain, release, amount, LFO...), `filterOn`, `cutoff`, `resonance`, and fields `*LfoShape`, `*LfoWave`,
  `*LfoSync`, `filterType`. Defined in `lm-plugin/src/instrument/shaping.rs`, added to every per-note instrument's schema
  by `add_instrument_functions` (`schema.rs`). The Sampler keeps only the volume envelope (`volPredelay`..`volAmount`),
  its engine applies it as an override of the file's own.
- Engine: `lm_plugin::instrument::Instrument<S: Synth>` (`mod.rs`, `piece`): per voice, after the synth renders,
  `SoundShaping::process` (`lm-dsp/src/sound_shaping.rs`: filter then volume envelope) and `release_frames`.
  `lm-compile` and `lm-render` only host the processor; nothing else knows the shaping.
- GUI: was `Tab::Envelopes` / `envelopes_tab` in `lm-gui/src/screens/instrument.rs`, now `shaping_section` /
  `envelopes_body`, called from `instrument_tab`.

## The classes

One function decides, in one place: `lm_port::envelopes::own_envelopes(plugin, format)` (GUI), mirrored in the engine
by `Synth::OWN_ENVELOPES` of each synth (a test in lm-session keeps them equal).

| instrument | own envelopes? | reason |
|---|---|---|
| tripleoscillator | none | three oscillators and a modulation matrix; no amplitude envelope (a 3 ms release only) |
| bitinvader | none | a drawn wavetable, only a release tail |
| organic | none | additive organ, constant sustain |
| watsyn | none | its envelope only crossfades the A/B wave pairs, the amplitude has none |
| slicert | none | slices play to their end, only a fade-out |
| sampler, format audio / kit / pads / none | none | plain samples, no envelope in the source |
| sampler, format sf2 / sfz / gig / pat | own | the file brings its envelopes (and the SoundFont's filters) |
| monstro | own | three ADSR envelopes and two LFOs through its matrix; it also fades itself on release |
| sid | own | the chip's ADSR per voice |
| freeboy | own | the Game Boy's channel envelopes and gate |
| nes | own | the NES channel envelopes (enable, loop, length) |
| opulenz | own | the OPL2's ADSR per operator |
| lb302 | own | its own decay and filter envelope (cutoff, envelope mod, decay) |
| kicker | own | the length, envelope slope and attack of the kick |
| vibed | own | the strings decay by themselves; the model sets how |
| mallets | own | struck bars, tubes and bowed models: the physical model and its ADSR knob |
| sfxr | own | attack, sustain, punch and decay of the effect |
| xpressive | own | the formulas receive the note time and the release (`t`, `rel`): the envelope is written in them |

lb302 and opulenz never had the shaping (they are not `Instrument<S>`); they stay without it. Third-party plugins
(CLAP, VST3, LV2) have no such parameters: no section.

## Migration (projects that set the shaping on an instrument that now has its own envelopes)

The sound must not change silently, and the engine must not double the envelopes of a project that never asked. So:

- Not in use (all amounts and LFO amounts zero, filter off, which is every project that never touched it): the engine
  does **not** run the shaping for an own-envelope synth (`Instrument::piece`, `shaped`), and the window does not show
  it.
- In use (any `*Amount`, `*LfoAmount` not zero or `filterOn`): the engine **keeps applying** it, the sound is the same
  as before, and the section is shown with the note "Kept from the imported project: this instrument has its own
  envelopes". Taking it off is setting the amounts back to zero and the filter off; the section stays open while the
  window does it (`kept_shaping`) and is gone at the next open.
- A mapping onto the instrument's own envelope was not chosen: the instruments' own envelopes differ in shape
  (monstro's three, the chips' stepped gates) and the shaping also carries a filter and LFOs; a mapping would change
  the sound. The Sampler's volume envelope already *is* the override of the file's own (`volAmount`), so it needs no
  move: the same parameters, the same sound.
- Sampler: switching the format to one with own envelopes hides the section unless it is in use (kept); to one without
  shows it. The Sampler has the volume envelope only (no cutoff, resonance or filter): the section shows only that.
