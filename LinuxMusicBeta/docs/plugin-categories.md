# Plugin categories: effect and instrument explorers

Proposal for a two-level taxonomy (category, then subcategory) for the effect explorer
(`crates/lm-gui/src/screens/effect_picker.rs`) and a matching instrument explorer. Read-only study; no code changed.
Everything below is derived from the registry (`internal_descriptors()` in `crates/lm-session/src/session.rs`),
`plugin_category` / `plugin_description` (`crates/lm-session/src/browser.rs`), `PLUGIN_NAMES`
(`crates/lm-gui/src/ui/i18n.rs`) and the Guitarix titles (`crates/lm-gui-plugins/src/panels/guitarix_units.rs`).

## 1. Inventory

| source | what | count |
|---|---|---|
| `lm-plugins-effects` `ALL`: native (incl. Maletomp, oscilloscope, spectrumanalyzer, vectorscope) | effects | 55 |
| `lm-plugins-effects` `calf/` | Calf effects, ids `calf-*` | 46 |
| `lm-plugins-analog` `ALL` | analog classics (named real units) | 18 |
| `lm-plugins-guitarix` `ALL` | Guitarix units, ids `gx-*`, titles from `guitarix_units.rs` | 97 |
| `lm-plugins-ampandir`, `lm-plugins-amplifikation` | guitar amp effects | 2 |
| `lm-plugins-instruments` | bitinvader, kicker, lb302, monstro, nes, organic, sfxr, slicert, vibed, watsyn, xpressive | 11 |
| tripleoscillator, sid, freeboy, opulenz, stk (`mallets`), sampler, testsine | instruments, one crate each | 7 |
| `lm-plugins-noteeffects` | arpeggiator, chords, scale, velocity (kind NoteEffect) | 4 |

Totals: **218 effects**, **18 instruments** (17 shown; `testsine` is a test fixture that should stay hidden),
4 note effects. There is no separate `avldrums` plugin any more: the AVL kits are content of the **Sampler**
(`lm-plugins-sampler/src/kits.rs`). No `swh/cmt/caps/tap` LADSPA ports are registered yet (see
`docs/ladspa-port-inventory.md`); when they land they need entries in the tables below.

Descriptions: every native plugin has one in `plugin_description`, **except** the 18 analog classics
(la2a, urei1176, fairchild670, dbx160x, dbx166xl, dbx266xl, dbx231, distressor, mdx1400, vx2000, pultec-eqp1a, pultec-meq5,
pultec-eqh2, pultec-hlf3c, re201, memoryman, emt140, fender6g15) and `testsine`; and **all 97 `gx-*` units have none**.
The "what it does" column below fills those gaps (from the id, the title and the unit's own header); entries
marked "verify" are my reading of the Guitarix title and should be checked against the panel or the source.

### Current state of the categories (what is wrong today)

`plugin_category` returns one flat level. Today's folders and sizes: Analog classics 18, Dynamics 10, Filters and EQ 10,
Distortion 10, Delay/reverb/modulation 17, Stereo 3, Pitch 3, **Calf Studio Gear 46**, **Guitar rack 97**, Other.
Problems:

1. **Two folders are origin, not function**: Calf (46 items of every kind: compressors, EQs, reverbs, vocoder) and
   Guitar rack (97 items: amps, 40 pedals, delays, reverbs, choruses...). Someone looking for "a flanger" must open
   four folders. Analog classics is also origin.
2. **Mis-filed or unfiled**: `oscilloscope`, `spectrumanalyzer`, `vectorscope` (and the note effects arpeggiator,
   chords, scale, velocity; `testsine`) fall into "Other". `amplifier` (gain/pan/phase) sits in Dynamics. `exciter`,
   `restoration`, `isolator` and `bassbooster` sit in "Filters and EQ" (exciter is saturation, restoration is repair).
   `polish` (one-knob enhancer) sits in Dynamics. `dispersion` (all-pass phase smear) and `frequencyshifter` have no
   obvious home. `ampandir`/`amplifikation` (amps) sit in "Distortion". `vibratodoppler`, `doubler`, the reverbs, the
   delays, and the modulators share one 17-item folder "Delay, reverb and modulation".
3. **Dead keys**: `ORDER` in `effect_picker.rs` lists `"eq"` and `"delay-reverb"`, which `plugin_category` never returns.
4. **Duplicate shown names** between native, Calf and Guitarix: Compressor, Graphic EQ, Chorus, Flanger, Phaser,
   Tremolo, Delay, Plate Reverb exist twice (native and `gx-`); `gx-gx-distortion` ("Multi Band Distortion") vs
   `gx-mbd` ("MultiBand Distortion") are near-identical titles. Once the folders are by function these pairs land side by
   side and become indistinguishable: the explorer must show an origin tag (a small "Guitarix" / "Calf" badge, see 2.3).
5. **Instruments**: only `plugin_category`'s instrument arm exists; `sampler` mixes SoundFont, SFZ, GIG and AVL kits under
   "Samplers and drums" with `kicker`, and there is no instrument explorer yet (instruments are chosen from menus / the
   browser tree).

## 2. Proposed taxonomy

### 2.1 Decision: analog classics are not a category

Recommendation: **classics go under their function, with a "Classic" flag** (a badge on the card, plus a filter chip
"Classics only" in the explorer's top bar, plus the search keyword `classic`). Reasons: (a) the user looks for a
function ("a compressor", "a spring reverb"), and a 1176 next to the other compressors is where they compare it;
(b) "Analog classics" is a bag of 18 unrelated functions (compressors, EQs, echoes, reverbs, a vocal channel) and no
subcategory could be coherent; (c) the same logic already applies to Calf and Guitarix: origin becomes a badge and a
filter, not a folder. A user who wants the real-gear folder gets it with one click on the chip. The flag would be a
new `classic: bool` next to the description (a static list of the 18 ids plus Maletomp is enough).

### 2.2 Third-party plugins

Keep a top-level **Third party** with the format subfolders **CLAP / VST3 / LV2 / LADSPA** (already what
`third_party_category` does: it is the second level, so the two-level rule holds). Inside a format, plugins that declare a
category (CLAP `features`, LV2 class, VST3 subcategories, LADSPA has none) are shown grouped by that declared
category as a header inside the grid (not a third folder level), so each format list stays browsable without us
guessing; plugins with no declaration go under "Uncategorised". The same Third party top level appears in both the
effect and the instrument explorer, filtered by whether the plugin is an instrument.
Search and the "All" view cross every folder; third-party items carry a format badge.

### 2.3 Cross-cutting facets (chips, not folders)

Origin (Native, Calf, Guitarix, Third party), Classic, Pedal (a stompbox-format face, `rack` pedal kit), Mono/Stereo.
These absorb everything that made "Calf" and "Guitar rack" tempting as folders.

### 2.4 Effect explorer: 10 categories, 32 subcategories

Item counts are in section 4.

Guitar placement decision: **overdrive and fuzz pedals live under Saturation and distortion** (function first), and
"Guitar and bass" holds what is specific to the guitar signal path: amps and preamps, cabinets and IRs, boosters and
buffers. The "Pedal" facet gives a guitarist the whole pedalboard in one click. (Open question 1.)

### 2.5 Instrument explorer: 5 categories + MIDI effects

Synths (Subtractive; Wavetable, additive and formula), Samplers and drums (Samplers and loop slicers; Drum synths),
Chip and retro (Chip emulations; Sound-effect generators), Physical models (Strings and mallets), MIDI effects (Note
generators and filters). I did not create FM, modular, SoundFont/SFZ or Drums-and-kits subfolders: there is no FM
synth besides OPL (kept in Chip emulations, because it *is* the OPL2 chip and the user expects it there), no modular
synth, and SoundFont/SFZ/GIG/AVL are all one plugin, the Sampler. See open question 2 for AVL kits.

## 3. Full assignment table

Grouped by new category / subcategory; "folder now" is today's `plugin_category` label. Third-party plugins are not
listed (they follow 2.2). The notable moves are collected in 3.1 right after.

### 3.1 Notable re-categorisations and flagged problems

- Unfiled today, now placed: `oscilloscope`, `spectrumanalyzer`, `vectorscope` -> Utility and analysis / Analysis and meters;
  note effects -> MIDI effects (instrument explorer); `testsine` hidden.
- `amplifier` (Dynamics -> Utility / Gain); `restoration` (Filters and EQ -> Utility / repair); `exciter`, `polish`
  (Filters and EQ / Dynamics) -> Saturation / Warmth and exciters; `dispersion` -> EQ and filters / Filters;
  `frequencyshifter` (Pitch) -> Modulation / Ring, shift and vocoder; `ampandir`, `amplifikation` (Distortion) ->
  Guitar and bass / Amps; `isolator`, `crossovereq`, `calf-xover*` -> Graphic EQ and band splitting;
  `slewdistortion` -> Waveshapers and folders.
- `calf-compensationdelay` is a utility (time alignment), not a delay effect. `calf-pulsator` is a tremolo/auto-pan.
  `calf-multibandenhancer`, `calf-bassenhancer` and `gx-bassenhancer` are exciters, not EQ. `calf-emphasis` is a fixed EQ curve.
- The 97 Guitarix units are spread over 14 subcategories (14 fuzz, 10 boosters, overdrive with the native ones;
  chorus/flanger/phaser/delay/reverb/compressor families join their native siblings).
- Classics move out of their folder: compressors (la2a, urei1176, fairchild670, dbx160x/166xl/266xl, distressor,
  maletomp, mdx1400; vx2000 is a vocal channel strip filed with the compressors), EQs (four Pultecs, dbx231), echoes
  (re201, memoryman), reverbs (emt140, fender6g15).
- Uncertain Guitarix titles to verify: `gx-hornet`, `gx-ruin`, `gx-rolandwah` (Roland Double Beat is really a fuzz
  with a wah-like filter), `gx-mole`, `gx-hogsfoot`, `gx-feedback`, `gx-mbe` (title says echo).
- Small subfolders kept on purpose: "Reverse, granular and special" (3, `scatterdelay` is the only granular one),
  "Pitch" (3) and "Utility and analysis" would be hidden if merged into a neighbour.
- Reverb has no "Special" subfolder: nothing registered is neither room/hall nor plate/spring (no shimmer, no gated).

### 3.2 Effects

#### Dynamics / Compressors (19)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `mdx1400` | Behringer Autocom Pro MDX1400 | Compressor/expander/gate/de-esser (Behringer Autocom Pro) | Analog classics |
| `vx2000` | Behringer Ultravoice VX2000 | Vocal channel: mic pre, expander, tube, compressor, EQ, de-esser (Behringer Ultravoice) | Analog classics |
| `calf-compressor` | Calf Compressor | Calf's stereo compressor: RMS or peak detection, knee, ratio, makeup and mix | Calf Studio Gear |
| `calf-monocompressor` | Calf Mono Compressor | Calf's mono compressor: threshold, ratio, knee, attack, release, makeup and mix | Calf Studio Gear |
| `calf-sidechaincompressor` | Calf Sidechain Compressor | Calf's sidechain compressor: keyed by its own signal or another channel, with ten filter modes for the key | Calf Studio Gear |
| `compressor` | Compressor | Evens out the loud and quiet parts | Dynamics |
| `gx-compressor` | Compressor | Compressor | Guitar rack |
| `curvedynamics` | Curve Dynamics | Compressor, limiter, expander and gate on 15 transfer curves, with a stereo link | Dynamics |
| `dbx160x` | dbx 160X | VCA compressor/limiter with OverEasy knee (dbx 160X) | Analog classics |
| `dbx166xl` | dbx 166XL | Two-channel compressor/limiter/gate (dbx 166XL) | Analog classics |
| `dbx266xl` | dbx 266XL | Two-channel compressor/gate with Over Easy (dbx 266XL) | Analog classics |
| `dynamicsprocessor` | Dynamics Processor | Compressor and expander with a drawn curve | Dynamics |
| `distressor` | Empirical Labs Distressor | Digitally controlled compressor with distortion modes (Empirical Labs Distressor) | Analog classics |
| `fairchild670` | Fairchild 670 | Stereo vari-mu tube limiter (Fairchild 670) | Analog classics |
| `maletomp` | Maletomp | Handmade tube vari-mu compressor: stereo linked, four modes, one big VU | Analog classics |
| `scdynamics` | SC Dynamics | Studio compressor and expander: SC1 to SC4, SC4m, SE4 and Dyson characters, with a key input | Dynamics |
| `gx-susta` | Sustainer | Sustainer (compressor-like) | Guitar rack |
| `la2a` | Teletronix LA-2A | Opto leveling amplifier: slow, smooth compression (Teletronix LA-2A) | Analog classics |
| `urei1176` | UREI 1176LN | FET limiting amplifier: fast, aggressive compression (UREI 1176LN) | Analog classics |

#### Dynamics / Limiters and clippers (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-limiter` | Calf Limiter | Calf's lookahead limiter with oversampling and automatic release control | Calf Studio Gear |
| `calf-psyclipper` | Calf Psychoacoustic Clipper | Calf's psychoacoustic clipper: its distortion shaped by the spectrum, hidden under the loud parts | Calf Studio Gear |
| `calf-sidechainlimiter` | Calf Sidechain Limiter | Calf's sidechain limiter: a multiband limiter with a fifth band from another channel | Calf Studio Gear |
| `peaklimiter` | Peak Limiter | Look-ahead true-peak limiter: drive, ceiling, auto release, a clean, FET or diode character | Dynamics |
| `juicy-limiter` | Juicy Limiter | Compressor, look-ahead limiter, gate and saturator in one: RMS detection, a ceiling up to +12 dB, sidechain | Dynamics |
| `juicy-compressor` | Juicy Compressor | Compressor with eight types (hard, medium, vintage, soft, and TCR release) and a fixed 0 dBFS look-ahead limiter, sidechain | Dynamics |

#### Dynamics / Gates and expanders (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-abgate` | abGate | Noise gate | Guitar rack |
| `calf-gate` | Calf Gate | Calf's gate: an expander under a threshold, with ratio, knee and a limit on reduction | Calf Studio Gear |
| `calf-sidechaingate` | Calf Sidechain Gate | Calf's sidechain gate: opened by its own signal or another channel, with filters on the key | Calf Studio Gear |
| `gx-expander` | Expander | Expander | Guitar rack |
| `noisegate` | Noise Gate | Noise gate with key filters, hold, hysteresis and look-ahead; gate or duck | Dynamics |

#### Dynamics / De-essers and transients (3)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-deesser` | Calf Deesser | Calf's de-esser: compresses only the sibilance band, split or wide | Calf Studio Gear |
| `calf-transientdesigner` | Calf Transient Designer | Calf's transient designer: boosts or softens the attack and the release of each hit | Calf Studio Gear |
| `deesser` | De-esser | Takes the harsh s sounds of a voice down | Dynamics |

#### Dynamics / Multiband (6)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-multibandcompressor` | Calf Multiband Compressor | Calf's four-band compressor: each band compressed on its own, then summed | Calf Studio Gear |
| `calf-multibandgate` | Calf Multiband Gate | Calf's multiband gate: four bands, each with its own expander, split by a crossover | Calf Studio Gear |
| `calf-multibandlimiter` | Calf Multiband Limiter | Calf's multiband limiter: four bands limited together with weights, lookahead and oversampling | Calf Studio Gear |
| `lomm` | LOMM | A compressor with upward and downward bands | Dynamics |
| `gx-mbc` | Multi Band Compressor | Multiband compressor | Guitar rack |
| `gx-mbcs` | Multi Band Compressor Stereo | Stereo multiband compressor | Guitar rack |

#### EQ and filters / Parametric and tone EQ (12)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-tonemodul` | 3 Band EQ | Three-band EQ | Guitar rack |
| `bassbooster` | Bass Booster | Adds weight to the low end | Filters and EQ |
| `gx-baxandall` | Baxandall | Baxandall bass/treble tone control | Guitar rack |
| `calf-equalizer12band` | Calf Equalizer 12 Band | Calf's 12-band equalizer: passes, shelves and eight bells, each on both sides, one side, mid or side | Calf Studio Gear |
| `calf-equalizer5band` | Calf Equalizer 5 Band | Calf's 5-band equalizer: two shelves and three bells, each on both sides, one side, mid or side | Calf Studio Gear |
| `calf-equalizer8band` | Calf Equalizer 8 Band | Calf's 8-band equalizer: passes, shelves and four bells, each on both sides, one side, mid or side | Calf Studio Gear |
| `eq` | Equalizer | Parametric equalizer with a spectrum | Filters and EQ |
| `gx-eq` | Peak EQ | Four-band peak EQ | Guitar rack |
| `pultec-eqh2` | Pultec EQH-2 | Passive two-band program EQ (Pultec EQH-2) | Analog classics |
| `pultec-eqp1a` | Pultec EQP-1A | Passive tube program EQ: boost and cut at the same frequency (Pultec EQP-1A) | Analog classics |
| `pultec-meq5` | Pultec MEQ-5 | Passive tube midrange EQ: low peak, mid dip, high peak (Pultec MEQ-5) | Analog classics |
| `gx-eqs` | Scaleable EQ | Ten-band scaleable parametric EQ | Guitar rack |

#### EQ and filters / Graphic EQ and band splitting (9)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-equalizer30band` | Calf Equalizer 30 Band | Calf's 30-band graphic equalizer: Butterworth, Chebyshev or elliptic bands, linked or per side | Calf Studio Gear |
| `calf-xover2band` | Calf X-Over 2 Band | Calf's two-band crossover: the bands come out as two outputs a channel can send on, the main output is their sum | Calf Studio Gear |
| `calf-xover3band` | Calf X-Over 3 Band | Calf's three-band crossover: the bands come out as three outputs a channel can send on, the main output is their sum | Calf Studio Gear |
| `calf-xover4band` | Calf X-Over 4 Band | Calf's four-band crossover: the bands come out as four outputs a channel can send on, the main output is their sum | Calf Studio Gear |
| `crossovereq` | Crossover EQ | Splits the sound in bands with their own gain | Filters and EQ |
| `dbx231` | dbx 231 | 31-band graphic equaliser (dbx 231) | Analog classics |
| `graphiceq` | Graphic EQ | 31-band third-octave graphic equalizer: the bands sum to the curve the faders draw | Filters and EQ |
| `gx-graphiceq` | Graphic EQ | Graphic EQ | Guitar rack |
| `isolator` | Isolator | Three-band DJ isolator: cut or boost low, mid and high from -70 to +6 dB | Filters and EQ |

#### EQ and filters / Filters (8)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-biquad` | BiQuad Filter | Generic biquad filter | Guitar rack |
| `calf-emphasis` | Calf Emphasis | Calf's emphasis: RIAA, CD, tape and FM pre-emphasis and de-emphasis curves | Calf Studio Gear |
| `calf-filter` | Calf Filter | Calf's filter: 6 to 36 dB/oct low-pass, high-pass, band-pass, band-reject or all-pass, gliding | Calf Studio Gear |
| `dispersion` | Dispersion | Smears the phase of the sound | Delay, reverb, modulation |
| `dualfilter` | Dual Filter | Two filters in series or in parallel | Filters and EQ |
| `gx-low-highpass` | Low/High Filter | Low-pass plus high-pass pair | Guitar rack |
| `gx-moog` | Moog Filter | Moog ladder filter | Guitar rack |
| `pultec-hlf3c` | Pultec HLF-3C | Passive high-pass and low-pass filter set (Pultec HLF-3C) | Analog classics |

#### EQ and filters / Modulated filters and wah (8)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-envelopefilter` | Calf Envelope Filter | Calf's envelope filter: a filter swept by the playing, an auto-wah | Calf Studio Gear |
| `calf-filterclavier` | Calf Filterclavier | Calf's filterclavier: a filter whose cutoff follows the notes played into the channel, the velocity setting the resonance | Calf Studio Gear |
| `gx-crybaby` | Crybaby | Dunlop Cry Baby wah | Guitar rack |
| `filterlab` | Filter Lab | Modulated filters: AutoWah with a tempo LFO, two Lorenz-fractal sweeps and a 303-style filter | Filters and EQ |
| `gx-gcb-95` | GCB 95 | Dunlop GCB-95 wah | Guitar rack |
| `hermesfilter` | Hermes Modular Filter | Modular filter path: LFOs and oscillators into ring modulators and a three-band split, each band with its filter and echo | Filters and EQ |
| `gx-rolandwah` | Roland Double Beat | Roland Double Beat (wah/fuzz; verify) | Guitar rack |
| `gx-wah` | Wah | Auto/pedal wah | Guitar rack |

#### Saturation and distortion / Warmth and exciters (10)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-bassenhancer` | Bass Enhancer | Bass enhancer | Guitar rack |
| `calf-bassenhancer` | Calf Bass Enhancer | Calf's bass enhancer: harmonics of the lows to make them heard on small speakers | Calf Studio Gear |
| `calf-exciter` | Calf Exciter | Calf's exciter: harmonics of the highs above a scope frequency, with a ceiling | Calf Studio Gear |
| `calf-multibandenhancer` | Calf Multiband Enhancer | Calf's multiband enhancer: four bands, each with a stereo base, harmonics and a solo | Calf Studio Gear |
| `calf-saturator` | Calf Saturator | Calf's saturator: drive, blend between even and odd harmonics, tone filters | Calf Studio Gear |
| `calf-tapesimulator` | Calf Tape Simulator | Calf's tape simulator: speed wobble, hiss, magnetic transients and saturation | Calf Studio Gear |
| `exciter` | Exciter | Harmonic exciter: adds harmonics to a high band and weight to the low end; solo to hear what it adds | Filters and EQ |
| `harmonicgen` | Harmonic Generator | Ten harmonic levels build the waveform, or Chebyshev distortion with a drive | Distortion |
| `polish` | Polish | One-knob enhancer: six characters over a four-band engine, level-matched, with a -1 dBTP safety limiter | Dynamics |
| `valvewarmth` | Valve Warmth | Tube line-amp saturator: overdrive, sigmoid, tube, valve and rectifier modes | Distortion |

#### Saturation and distortion / Overdrive and distortion (13)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `bassdrive` | Bass Drive | Multiband bass overdrive: a clean low end and dirt on the mids and highs, blended to taste | Distortion |
| `gx-coverd` | C Overdrive | Crowther Hot Cake style overdrive | Guitar rack |
| `gx-bossds1` | DS1 | Boss DS-1 distortion | Guitar rack |
| `gx-eldist` | Electra Distortion | Electra distortion | Guitar rack |
| `gx-hornet` | Hornet | Hornet (fuzz/overdrive; verify) | Guitar rack |
| `gx-gx-distortion` | Multi Band Distortion | Distortion (title duplicates Multi Band Distortion) | Guitar rack |
| `gx-mbd` | MultiBand Distortion | Multiband distortion | Guitar rack |
| `gx-mxrdis` | MXR Distortion Plus | MXR Distortion+ | Guitar rack |
| `gx-overdrive` | Overdrive | Overdrive | Guitar rack |
| `gx-aclipper` | Rat | ProCo Rat style distortion | Guitar rack |
| `gx-ruin` | Ruiner | Ruiner (distortion/fuzz; verify) | Guitar rack |
| `gx-thick-distortion` | Thick Distortion | Thick distortion | Guitar rack |
| `gx-ts9sim` | Tube Screamer | Ibanez Tube Screamer overdrive | Guitar rack |

#### Saturation and distortion / Fuzz (14)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-astrofuzz` | Astrotone Fuzz | Astrotone fuzz | Guitar rack |
| `gx-axface` | Axis Face | Axis Face (Fuzz Face variant) | Guitar rack |
| `gx-bfuzz` | Bass Fuzz Pedal | Bass fuzz | Guitar rack |
| `gx-bmp` | BigMuffPi | Big Muff Pi fuzz | Guitar rack |
| `gx-buzz` | Buzz Box | Buzz Box fuzz | Guitar rack |
| `gx-cstbt1` | Colorsound Tone Blender | Colorsound Tone Blender fuzz | Guitar rack |
| `gx-ffreak` | Fat Furry Freak | Fat Furry Freak fuzz | Guitar rack |
| `gx-foxeylady` | Foxey Lady | Foxx Tone Machine style fuzz | Guitar rack |
| `gx-fuzzdrive` | Fuzz Drive | Fuzz drive | Guitar rack |
| `gx-fuzzface` | Fuzz Face | Fuzz Face | Guitar rack |
| `gx-fuzzfacefm` | Fuzz Face Fuller | Fuzz Face, Fuller Mod | Guitar rack |
| `gx-fuzzfacerm` | Fuzz Face Mayer | Fuzz Face, Mayer | Guitar rack |
| `gx-fumaster` | Fuzz Master | Fuzz Master | Guitar rack |
| `gx-muff` | Muff | Big Muff variant | Guitar rack |

#### Saturation and distortion / Waveshapers and folders (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-mbclip` | MultiBand Clipper | Multiband clipper | Guitar rack |
| `slewdistortion` | Slew Distortion | Distortion that limits how fast the wave moves | Distortion |
| `wavefolder` | Wave Folder | Nine waveshapers: folding, sine wrap, crossover, diode, pointer cast, shaper, disintegrator, sine fold and an oversampled clipper | Distortion |
| `waveshaper` | Waveshaper | Distortion by a drawn curve | Distortion |
| `gx-distortion2` | WaveSharper | Waveshaper distortion | Guitar rack |

#### Saturation and distortion / Lo-fi and bit reduction (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `bitcrush` | Bitcrush | Lowers the sample rate and the bit depth | Distortion |
| `gx-bitdowner` | BitDowner | Bit and sample-rate reducer | Guitar rack |
| `calf-crusher` | Calf Crusher | Calf's crusher: linear or logarithmic bit reduction and sample-rate reduction with an LFO | Calf Studio Gear |
| `vinyllofi` | Vinyl and Lo-Fi | Record and lo-fi ageing: worn vinyl, lo-fi console, GSM phone codec, aliasing and two decimators | Distortion |

#### Guitar and bass / Amps and preamps (6)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-ampstack` | Amp | Amp: pre-amp, tone stack, power stage | Guitar rack |
| `ampandir` | Amp + IR | Guitar amp models (NAM) and impulse responses | Distortion |
| `amplifikation` | Amplifikation Lite | Guitar amp: clean, rhythm and lead channels, after Kuassa's Amplifikation Lite | Distortion |
| `kuassa-lite` | Kuassa Lite | Kuassa Lite: the Amplifikation Lite amp, lighter on the CPU with a slight loss of fidelity | Distortion |
| `gx-ampmodul` | Postamp | Postamp (amp output stage) | Guitar rack |
| `gx-poweramp` | PowerAmp | Power amp stage | Guitar rack |
| `gx-amp-tonestack` | Tonestack | Amp tone stack (Fender/Marshall/Vox styles) | Guitar rack |

#### Guitar and bass / Cabinets and impulse responses (3)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-pre` | Amp Impulse | Amp response impulse (preamp IR) | Guitar rack |
| `gx-cab` | Cabinet | Guitar cabinet simulation | Guitar rack |
| `gx-ir` | ImpulseResponse | Loads an impulse response | Guitar rack |

#### Guitar and bass / Boosters and buffers (10)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-bboom` | Bass Boom | Bass boom booster | Guitar rack |
| `gx-buffb` | Buffer Booster | Buffer booster | Guitar rack |
| `gx-hfb` | HF Brightener | High-frequency brightener | Guitar rack |
| `gx-hogsfoot` | Hogs Foot | Hog's Foot bass preamp/booster (verify) | Guitar rack |
| `gx-lpbboost` | LPB-1 Booster | Vox/Dallas LPB-1 clean booster | Guitar rack |
| `gx-rangem` | Rangemaster | Rangemaster treble booster | Guitar rack |
| `gx-scream` | Screaming Bird | Screaming Bird treble booster | Guitar rack |
| `gx-mole` | The Mole | The Mole booster (verify) | Guitar rack |
| `gx-trbuff` | Transistor Buffer | Transistor buffer | Guitar rack |
| `gx-highbooster` | Treble Boost | Treble boost | Guitar rack |

#### Modulation / Chorus and ensemble (6)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-multichorus` | Calf Multi Chorus | Calf's multi chorus: up to eight voices, an LFO, overlap and two band-pass filters | Calf Studio Gear |
| `chorus` | Chorus | Stereo bucket-brigade chorus and ensemble, with a vibrato mode | Delay, reverb, modulation |
| `gx-chorus` | Chorus | Chorus | Guitar rack |
| `gx-chorus-mono` | Chorus Mono | Mono chorus | Guitar rack |
| `doubler` | Fractal Doubler | Artificial double tracking: a copy that wanders in time and pitch, placed across the stereo field | Delay, reverb, modulation |
| `gx-mbchor` | Multi Band Chorus | Multiband chorus | Guitar rack |

#### Modulation / Flanger (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-flanger` | Calf Flanger | Calf's flanger: a swept short delay with feedback, the sides on a stereo phase | Calf Studio Gear |
| `flanger` | Flanger | A short, swept delay with feedback | Delay, reverb, modulation |
| `gx-flanger` | Flanger | Flanger | Guitar rack |
| `gx-flanger-mono-gx` | Flanger GX | Flanger, Guitarix variant | Guitar rack |
| `gx-flanger-mono` | Flanger Mono | Mono flanger | Guitar rack |

#### Modulation / Phaser and vibe (6)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-phaser` | Calf Phaser | Calf's phaser: up to 12 stages swept by an LFO, with feedback and a stereo phase | Calf Studio Gear |
| `phaser` | Phaser | Studio phase shifter: 4 to 12 stages swept in octaves, with feedback | Delay, reverb, modulation |
| `gx-phaser` | Phaser | Phaser | Guitar rack |
| `gx-phaser-mono` | Phaser Mono | Mono phaser | Guitar rack |
| `gx-univibe` | Vibe | Uni-Vibe style phase vibrato | Guitar rack |
| `gx-univibe-mono` | Vibe Mono | Uni-Vibe style phase vibrato (mono) | Guitar rack |

#### Modulation / Tremolo, vibrato and rotary (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-pulsator` | Calf Pulsator | Calf's pulsator: sweeps each side's level with a wave, synced to the tempo if wanted | Calf Studio Gear |
| `calf-rotaryspeaker` | Calf Rotary Speaker | Calf's rotary speaker: the horn and the drum turning, chorale and tremolo speeds | Calf Studio Gear |
| `tremolo` | Tremolo | Tube tremolo: bias, optical, harmonic and auto-pan, free or locked to the tempo | Delay, reverb, modulation |
| `gx-tremolo` | Tremolo | Tremolo | Guitar rack |
| `vibratodoppler` | Vibrato and Doppler | A pitch vibrato and a moving-reflector Doppler in one box | Delay, reverb, modulation |

#### Modulation / Ring, shift and vocoder (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-ringmodulator` | Calf Ring Modulator | Calf's ring modulator with two LFOs | Calf Studio Gear |
| `calf-vocoder` | Calf Vocoder | Calf's vocoder: the key input shapes the channel's own signal in up to 32 bands, with noise, pan and solo per band | Calf Studio Gear |
| `frequencyshifter` | Frequency Shifter | Moves every frequency by a fixed amount | Pitch and frequency |
| `gx-ringmodulatorst` | Ring Modulator | Stereo ring modulator | Guitar rack |
| `gx-ring-modulator` | Ring Modulator Mono | Mono ring modulator | Guitar rack |

#### Delay and echo / Tape and analog (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-echo` | Echo | Echo | Guitar rack |
| `echofamily` | Echo Family | Tape delay, TAP stereo echo with cross, Haas and swap, and reverse delay; tempo sync and ducking | Delay, reverb, modulation |
| `memoryman` | Electro-Harmonix Deluxe Memory Man | Analog bucket-brigade delay with chorus/vibrato (EHX Deluxe Memory Man) | Analog classics |
| `re201` | Roland RE-201 Space Echo | Tape space echo with spring reverb (Roland RE-201) | Analog classics |
| `tapeecho` | Tape Echo | Tape loop echo: three playback heads, a speed that glides the pitch, wow, flutter, self-oscillation | Delay, reverb, modulation |

#### Delay and echo / Digital and multi-tap (14)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-vintagedelay` | Calf Vintage Delay | Calf's vintage delay: tape and plain delays synced to the tempo, ping-pong and stereo modes | Calf Studio Gear |
| `delay` | Delay | Echoes with feedback | Delay, reverb, modulation |
| `gx-delay` | Delay | Delay | Guitar rack |
| `gx-dide` | Digital Delay | Digital delay | Guitar rack |
| `gx-didest` | Digital Stereo Delay | Digital stereo delay | Guitar rack |
| `gx-duckdelay` | Duck Delay | Delay ducked by the input | Guitar rack |
| `gx-duckdelayst` | Duck Delay St | Stereo ducked delay | Guitar rack |
| `gx-feedback` | Feedback | Feedback loop effect (uncertain function; verify) | Guitar rack |
| `gx-mbdel` | MultiBand Delay | Multiband delay | Guitar rack |
| `gx-mbe` | MultiBand Echo | Multiband echo (per title) | Guitar rack |
| `multitapecho` | Multitap Echo | An echo with many taps | Delay, reverb, modulation |
| `gx-stereodelay` | Stereo Delay | Stereo delay | Guitar rack |
| `delaylab` | Stereo Delay Lab | Three stereo delays under one switch: L/C/R taps, cross-fed Canyon, and Scape locked to the tempo | Delay, reverb, modulation |
| `gx-stereoecho` | Stereo Echo | Stereo echo | Guitar rack |

#### Delay and echo / Reverse, granular and special (3)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-reversedelay` | Calf Reverse Delay | Calf's reverse delay: repeats that play backwards, synced to the tempo | Calf Studio Gear |
| `gx-reversedelay` | ReverseDelay | Reverse delay | Guitar rack |
| `scatterdelay` | Scatter Delay | Texture delays: a multi-tap Delayorama with random spread and a granular cloud | Delay, reverb, modulation |

#### Reverb / Room and hall (6)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-reverb` | Calf Reverb | Calf's stereo reverb: room sizes, decay, pre-delay, damping and cuts | Calf Studio Gear |
| `gx-freeverb` | Freeverb | Freeverb reverb | Guitar rack |
| `reverbsc` | ReverbSC | A lush stereo reverb | Delay, reverb, modulation |
| `roomreverbs` | Room Reverbs | Room reverbs: GVerb, JVRev and the TAP Reverberator's 43 rooms under one algorithm switch | Delay, reverb, modulation |
| `gx-stereoverb` | Stereo Verb | Stereo reverb | Guitar rack |
| `gx-zita-rev1` | Zita Rev1 | Zita Rev1 reverb | Guitar rack |

#### Reverb / Plate and spring (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `emt140` | EMT 140 | Plate reverb (EMT 140) | Analog classics |
| `fender6g15` | Fender Reverb (6G15) | Spring reverb and tremolo-era tank (Fender 6G15) | Analog classics |
| `platereverb` | Plate Reverb | Steel plate reverb: dense and bright, decay set in seconds, send filters, pre-delay and width | Delay, reverb, modulation |
| `gx-dattorros-progenitor` | Plate Reverb | Dattorro plate reverb | Guitar rack |
| `springreverb` | Spring Reverb | Tube-driven three-spring tank: chirp and drip, a boing when hit hard, dwell, tone and a damper | Delay, reverb, modulation |

#### Stereo and spatial / Width and enhancers (5)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `binauralpan` | Binaural Pan | Places a mono source around the head for headphones, by dummy-head responses in 5-degree steps | Stereo |
| `calf-haasenhancer` | Calf Haas Stereo Enhancer | Calf's Haas enhancer: a delayed copy of the middle pushed to each side, to spread a mono source | Calf Studio Gear |
| `calf-multispread` | Calf Multi Spread | Calf's multi spread: splits the signal across the stereo field with filters per band | Calf Studio Gear |
| `gx-panoram-enhancer` | Panoram Enhancer | Panorama/width enhancer | Guitar rack |
| `stereoenhancer` | Stereo Enhancer | Widens the stereo image | Stereo |

#### Stereo and spatial / Mid/side and routing (3)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-monoinput` | Calf Mono Input | Calf's mono input: turns a mono signal into a stereo one with balance, delay, stereo base and phase | Calf Studio Gear |
| `calf-stereotools` | Calf Stereo Tools | Calf's stereo tools: mid/side, mono sums and flips, per-side mute, phase, delay and balance, stereo base | Calf Studio Gear |
| `stereomatrix` | Stereo Matrix | Mixes the left and right channels | Stereo |

#### Pitch / Pitch shifting and octave (3)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `gx-smbpitchshift` | Detune | Pitch shifter (SMB algorithm), small detune | Guitar rack |
| `granularpitchshifter` | Granular Pitch Shifter | Shifts the pitch with grains | Pitch and frequency |
| `suboctave` | Sub-Octave | Octave divider: a square wave at 1/N of the input's pitch, with a tracking gate | Pitch and frequency |

#### Utility and analysis / Analysis and meters (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `calf-analyzer` | Calf Analyzer | Calf's analyzer: spectrum in eleven modes, levels and a goniometer; the audio passes untouched | Calf Studio Gear |
| `oscilloscope` | Oscilloscope | Shows the wave as it goes | Other |
| `spectrumanalyzer` | Spectrum Analyzer | Shows the frequencies as they go | Other |
| `vectorscope` | Vectorscope | Shows left against right | Other |

#### Utility and analysis / Gain, delay compensation and repair (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `amplifier` | Amplifier | Gain, pan and phase in one stage | Dynamics |
| `calf-compensationdelay` | Calf Compensation Delay | Calf's compensation delay: delays by the time sound takes to cross a distance at a temperature | Calf Studio Gear |
| `restoration` | Restoration | Declipper and DC offset remover: one switch for the two repairs | Filters and EQ |
| `gx-gain` | Volume | Plain gain stage | Guitar rack |
### 3.3 Instruments, note effects, hidden

#### Synths / Subtractive (3)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `lb302` | LB302 | A bass line synth | Synths |
| `monstro` | Monstro | A three-oscillator synth with a matrix | Synths |
| `tripleoscillator` | TripleOscillator | Three oscillators that modulate each other | Synths |

#### Synths / Wavetable, additive and formula (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `bitinvader` | BitInvader | A synth drawn from a single wave | Synths |
| `organic` | Organic | An additive organ | Synths |
| `watsyn` | Watsyn | A four-wave synth | Synths |
| `xpressive` | Xpressive | A synth you write as formulas | Synths |

#### Samplers and drums / Samplers and loop slicers (2)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `sampler` | Sampler | Plays SoundFonts, SFZ, GIG, patches, samples and kits | Samplers and drums |
| `slicert` | SlicerT | Slices a loop and plays the slices by key | Samplers and drums |

#### Samplers and drums / Drum synths (1)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `kicker` | Kicker | A bass drum made of a sweeping sine | Samplers and drums |

#### Chip and retro / Chip emulations (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `freeboy` | FreeBoy | The Game Boy sound chip | Chip and retro |
| `nes` | Nescaline | The NES sound chip | Chip and retro |
| `opulenz` | OpulenZ | An FM synth in the OPL2 chip style | Chip and retro |
| `sid` | SID | The C64 sound chip | Chip and retro |

#### Chip and retro / Sound-effect generators (1)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `sfxr` | sfxr | Retro sound effects from a few knobs | Chip and retro |

#### Physical models / Strings and mallets (2)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `mallets` | Mallets | Struck bars, tubes and bowed sounds | Synths |
| `vibed` | Vibed | Plucked strings you draw | Synths |

#### MIDI effects / Note generators and filters (4)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `arpeggiator` | Arpeggiator | Plays the held chord note by note | Other (note effects hidden from picker) |
| `chords` | Chords | Turns each note into a chord | Other (note effects hidden from picker) |
| `scale` | Scale | Keeps the notes inside a scale | Other (note effects hidden from picker) |
| `velocity` | Velocity | Reshapes the velocity of the notes | Other (note effects hidden from picker) |

#### Dev only (hidden) / Test (1)

| id | shown name | what it does | folder now |
|---|---|---|---|
| `testsine` | Test sine | Test oscillator for the test suite | Other |
## 4. Counts

Effects 218, instruments 17 shown (+1 hidden), MIDI effects 4. Largest effect subfolders: Digital and multi-tap 14,
Fuzz 14, Overdrive and distortion 13, Parametric and tone EQ 12 (all inside the 3-20 target); smallest are 3
(Reverse/granular, De-essers, Cabinets and IR, Pitch shifting, Mid/side) and the single-item Drum synths and
Sound-effect generators in the instrument explorer.

| category / subcategory | items |
|---|---|
| **Dynamics ** | **37** |
| &nbsp;&nbsp;Compressors | 19 |
| &nbsp;&nbsp;Limiters and clippers | 4 |
| &nbsp;&nbsp;Gates and expanders | 5 |
| &nbsp;&nbsp;De-essers and transients | 3 |
| &nbsp;&nbsp;Multiband | 6 |
| **EQ and filters ** | **37** |
| &nbsp;&nbsp;Parametric and tone EQ | 12 |
| &nbsp;&nbsp;Graphic EQ and band splitting | 9 |
| &nbsp;&nbsp;Filters | 8 |
| &nbsp;&nbsp;Modulated filters and wah | 8 |
| **Saturation and distortion ** | **46** |
| &nbsp;&nbsp;Warmth and exciters | 10 |
| &nbsp;&nbsp;Overdrive and distortion | 13 |
| &nbsp;&nbsp;Fuzz | 14 |
| &nbsp;&nbsp;Waveshapers and folders | 5 |
| &nbsp;&nbsp;Lo-fi and bit reduction | 4 |
| **Guitar and bass ** | **19** |
| &nbsp;&nbsp;Amps and preamps | 6 |
| &nbsp;&nbsp;Cabinets and impulse responses | 3 |
| &nbsp;&nbsp;Boosters and buffers | 10 |
| **Modulation ** | **27** |
| &nbsp;&nbsp;Chorus and ensemble | 6 |
| &nbsp;&nbsp;Flanger | 5 |
| &nbsp;&nbsp;Phaser and vibe | 6 |
| &nbsp;&nbsp;Tremolo, vibrato and rotary | 5 |
| &nbsp;&nbsp;Ring, shift and vocoder | 5 |
| **Delay and echo ** | **22** |
| &nbsp;&nbsp;Tape and analog | 5 |
| &nbsp;&nbsp;Digital and multi-tap | 14 |
| &nbsp;&nbsp;Reverse, granular and special | 3 |
| **Reverb ** | **11** |
| &nbsp;&nbsp;Room and hall | 6 |
| &nbsp;&nbsp;Plate and spring | 5 |
| **Stereo and spatial ** | **8** |
| &nbsp;&nbsp;Width and enhancers | 5 |
| &nbsp;&nbsp;Mid/side and routing | 3 |
| **Pitch ** | **3** |
| &nbsp;&nbsp;Pitch shifting and octave | 3 |
| **Utility and analysis ** | **8** |
| &nbsp;&nbsp;Analysis and meters | 4 |
| &nbsp;&nbsp;Gain, delay compensation and repair | 4 |
| **Synths ** | **7** |
| &nbsp;&nbsp;Subtractive | 3 |
| &nbsp;&nbsp;Wavetable, additive and formula | 4 |
| **Samplers and drums ** | **3** |
| &nbsp;&nbsp;Samplers and loop slicers | 2 |
| &nbsp;&nbsp;Drum synths | 1 |
| **Chip and retro ** | **5** |
| &nbsp;&nbsp;Chip emulations | 4 |
| &nbsp;&nbsp;Sound-effect generators | 1 |
| **Physical models ** | **2** |
| &nbsp;&nbsp;Strings and mallets | 2 |
| **MIDI effects ** | **4** |
| &nbsp;&nbsp;Note generators and filters | 4 |
| **Dev only (hidden) ** | **1** |
| &nbsp;&nbsp;Test | 1 |

## 5. Implementation notes (not done here)

- `plugin_category(id, instrument) -> (key, label)` becomes `(category_key, category_label, sub_key, sub_label)`; the
  browser entry `info` carries both keys; the picker's left column becomes a tree (category with its count, subcategory
  rows under it, "All" on top), the existing `ORDER` becomes the category order below.
- Category order: Dynamics, EQ and filters, Saturation and distortion, Guitar and bass, Modulation, Delay and echo,
  Reverb, Stereo and spatial, Pitch, Utility and analysis, Third party (CLAP, VST3, LV2, LADSPA). Instruments: Synths,
  Samplers and drums, Chip and retro, Physical models, MIDI effects, Third party.
- `Classic` and `Origin` come from id (prefix `calf-`, `gx-`, and the static classics list); add the 97 missing
  Guitarix descriptions and the 18 classics' descriptions to `plugin_description` (the table above has drafts).
- Remove dead keys `eq` and `delay-reverb` from `ORDER`.
