# Baixo LM study: string-end admittance (dead spots) and string aging (false beats)

Status: research and design study, 2026-12-14. No code changed. Scope: the physical bass model (`crates/lm-modeling`,
waveguide string, bridge coupling, fretting) for the Precision-style solid-body bass.

Read first: `docs/lm-modeling-architecture.md` (sections 2.4, 4.1, 4.4, 4.17), `docs/baixo-lm-precision.md`,
`docs/baixo-lm-reference-measurements.md`.

Marking used below:

- **[lit]** read in a search result or a fetched page (URL given). Where only a search summary was read, it is
  said so.
- **[known]** textbook or standard result, not re-read in this session.
- **[guess]** engineering proposal, to be fixed by measurement.
- **(unverified)** a number or claim from memory or from a secondhand source that was not confirmed in a primary
  source. Must be checked before it becomes a constant.

---

## 0. What exists in the code (baseline)

Read in `crates/lm-modeling/src`:

- `resonate/waveguide.rs`: bidirectional velocity-wave string. `StringParams` carries `bridge_reflection` and
  `nut_reflection` as **scalars** (`-1` rigid, magnitude at most 1), `t60: T60Curve` (two-point decay against
  frequency), `damped_t60_s`, `inharmonicity` (B), `pickup_pos`, `excite_pos`. The loss is a loop filter fitted per
  pitch (`LossFilter`, `DesignTable`). `set_nut_reflection` is already the finger/fret termination.
  `retermination` glides the rails for legato. There is **no frequency-dependent end admittance** and **no neck
  mode** in the string.
- `couple/bridge.rs`: `BridgeCoupling` with a single shared admittance `Y(s) = y0/(1 + s tau)` (one pole, a
  resistance `R` in series with a mass `M`), per-element weights, force back to each string as `2 w_i v`. This gives
  Weinreich-style coupling between strings through the bridge. Passive for `y0 >= 0`.
- `couple/sympathetic.rs`: sleeping-element rule (docs 2.4), which matters for the sympathetic case only.
- `control/fretting.rs`: finger as end condition (firm, buzz, flesh damping, dead note, pitch rise under pressure,
  vibrato). The fretting model sets the end condition at the fret; it does not model the neck's own resonances.

Consequence: the current model has **no mechanism for neck- or bridge-structure-dependent sustain** (dead spots) and
**no age parameter**. Both are the subject of this study.

---

## 1. String ends: bridge and nut/fret admittance, neck modes, dead spots

### 1.1 Physics

A string transfers energy to its supports through their mechanical admittance `Y(f) = v/F` at the termination. Energy
leaves the string at each partial in proportion to the real part of the admittance seen there. For a solid-body
instrument the bridge is stiff and the neck is much more mobile. Fleischer's group attributes most of the energy
loss at a given fret to the neck's motion, and the decay of a partial is short where the neck is strongly mobile at
that partial's frequency and at that fret position (Fleischer & Zwicker 1998; Fleischer 1999; both below).

A **dead spot** is a fret position where one partial couples to a neck mode (a structural resonance of the neck
perpendicular to the fretboard). The partial then loses energy quickly, so the note's decay is much shorter than at
neighbouring frets. Dead spots are instrument-specific: each neck has its own pattern of modes, so the pattern of
short-decay frets is a fingerprint of the instrument.

### 1.2 Published measurements and numbers

- **Decay measure.** Fleischer defines sustain as the time the total output of the neck pickup takes to fall by
  30 dB, and shows decay normally shortens as fret number rises, with a dead spot as an unusually short decay at one
  fret (e.g. the 4th fret on a Stratocaster D string, as quoted in the ASA summary) [lit: ASA 137th meeting press
  summary, https://acoustics.org/pressroom/httpdocs/137th/fleischer.html, search summary].
- **Conductance is the diagnostic.** Fleischer & Zwicker report an inverse relation between string decay time and
  the magnitude of the neck driving-point conductance (velocity over force, measured perpendicular to the fretboard
  at string/fret positions with a vibrometer). A local high conductance indicates a dead spot [lit: Fleischer 1999,
  "Investigating Dead Spots of Electric Guitars", Acta Acustica united with Acustica 85(1),
  https://www.ingentaconnect.com/contentone/dav/aaua/1999/00000085/00000001/art00020, search summary; Fleischer &
  Zwicker 1998, "Mechanical vibrations of electric guitars", Acta Acustica united with Acustica 84(4): 758-765, cited
  in search results, abstract not retrieved].
- **Bass.** Fleischer's bass series: "Dead Spots of Electric Basses I. Vibrations" (1999) and "II. Diagnosis" (2000),
  Beiträge zur Vibro- und Psychoakustik 1/00, Neubiberg [lit: https://www.unibw.de/lrt4/veroeffentlichungen/2000_1_basses-_ii-diagnosis.pdf,
  table of contents and abstract only, full measurements not read]. The 2000 report states that conductance is
  taken at nut and frets and combined into a "fingerprint" landscape of dead spots.
- **Modern confirmation of the mechanism.** Paté, Le Carrou & Fabre (2014), "Predicting the decay time of solid body
  electric guitar tones", JASA, doi 10.1121/1.4871360, https://hal.archives-ouvertes.fr/hal-01461740/ [lit: abstract
  page]. They use two damping sources: the isolated string's intrinsic damping, and damping by coupling to the neck,
  computed from the out-of-plane neck conductance. The pickup adds no meaningful damping. The prediction needs only
  those two inputs. The full PDF would not decode in this session, so the formula and error figures are
  **(unverified)**.
- **Player grip.** Le Carrou, Paté & co. (2019), JASA, https://hal.sorbonne-universite.fr/hal-02495624 [lit:
  abstract summary]: the player's grip on the neck shifts modal parameters and can extend decay near a dead spot.
  This is a time-varying end condition, which the fretting model already partly covers.
- **Neck and bridge admittance measurements** on electric guitars: ISMA 2017, paper 71,
  https://isma2017.cirmmt.mcgill.ca/proceedings/pdf/ISMA_2017_paper_71.pdf [lit: search summary; authors and
  numbers not read]. Measured at the bridge and at the open, 2nd, 4th, 6th, 8th, 10th fret positions.
- **Bass neck resonance frequencies and T60 per fret for a P-bass.** Not found as numbers. **(unverified)** The
  first bending modes of a bass neck are usually in the low hundreds of hertz; this must be measured.

### 1.3 Body wood: correction to the brief

The brief cites blind-test evidence that body wood barely changes a solid-body's tone. **I could not confirm that
evidence.** What was found:

- Jasiński, Oleś, Tokarczyk & Pluta (2021), "On the Audibility of Electric Guitar Tonewood", Archives of Acoustics
  46(4): 571-578, doi 10.24425/aoa.2021.138150,
  https://journals.pan.pl/Content/121810/PDF-MASTER/aoa.2021.138150.pdf [lit: search summary]. Their measurements
  show differences in spectral envelope and level between tonewood samples. They note that body influence is often
  assumed negligible because of string-body feedback; they do not claim a blind test showed no audible effect, and
  the search summary does not say whether a formal blind listening test was run.
- Merchel, Altinsoy & Olson (2019), JASA, on steel-string **acoustic** guitars (bracewood, soundboard), https://tu-dresden.de/ing/elektrotechnik/ias/aha/ressourcen/dateien/professur/publikationen/Merchel2019jasa-Guitar_Quality.pdf
  [lit: search summary]. Not an electric instrument, so it is not evidence for solid-body electrics.
- Sorbonne study on steel-string acoustics: back/side wood has a marginal effect on body modes and perceived sound
  [lit: search summary, acoustic instruments only].
- Fleischer 1998 and Paté 2014 both make the point that the **neck** and the string ends matter for sustain, which
  supports modelling admittance and not body timbre.

Recommendation: model only what the ends do to the string (admittance, sustain, dead spots). Do not model body
wood timbre for Baixo LM. If the user wants a body-wood control later, it needs its own listening test, not this
study.

### 1.4 Candidate algorithms

Notation: `Z0` = the string's wave impedance (force per velocity, unit in the code's normalisation); `Y(s)` = end
admittance (velocity per force) of a support; the reflection is
`R(s) = -(1 - Z0 Y(s))/(1 + Z0 Y(s))` with the sign set so a rigid end gives `-1` as in the code.
Passivity: `Re Y >= 0` implies `|R| <= 1`.

**A. Scalar reflection (current).** `nut_reflection`, `bridge_reflection` as gains.
- Cost: 0. Stability: trivially stable for `|R| <= 1`.
- Gives: a flat loss per round trip. No dead spots, no per-partial sustain.

**B. Per-note loss table from neck conductance (table-driven).** Make the loss filter's target `T60(f)` for a note on
a fret depend on a measured conductance `G(f, fret)` through a `Delta alpha_k = c * Re G(f_k, fret)` term (the
Paté-style two-input prediction). Compute it once per (pitch, fret) when the note is set, using the existing
`DesignTable` and `design_loop_biquad` path (`resonate/loss.rs`).
- Cost: zero per sample. Design cost is the existing one (about 0.2 ms per retune, by the module doc).
- Stability: the loss filter is already designed passive; a larger loss keeps it so if the gain stays `<= 1`.
- Gives: dead spots at specific frets and partials, instrument fingerprint, and the correct trend (higher
  conductance, shorter decay). It does not give modal beating at the end.
- Limit: the coupling strength `c` and the conductance curve are instrument data. Without measurements it is a
  guess.

**C. Modal end admittance as a reflection filter.** Fit `Y(s) = sum_m r_m s/(s^2 + 2 zeta_m w_m s + w_m^2)` per
support (2 to 4 modes), convert each mode to a digital biquad by bilinear transform (passive-real, so the discrete
filter stays passive), and use `R(z)` at the nut/fret/bridge end of the rails.
- Cost: about 5 multiply-adds per mode per end per sample. With 3 modes at the bridge and 3 at the fret end:
  about 30 multiply-adds per string per sample. For 4 strings at 48 kHz this is about 6 M MAC/s, well under 1 % of a
  core [calc].
- Stability: passive `Y` with a bilinear transform gives `|R| <= 1`. Enforce by clamping `zeta_m >= 0` and
  `r_m >= 0`. Check with a test sweep of `|R(e^{jw})| <= 1`.
- Gives: partial-dependent sustain, including dead spots when a fitted neck mode sits near a partial, and a
  continuous sustain change with fret position if the end admittance moves with the fret.
- Limit: the reflection filter couples the end to the string only at the end; it does not add energy to the
  structure. Good for dead spots that are short-decay at the string's end, which is the standard view.

**D. Explicit string-neck coupling (physical).** Add a neck modal oscillator per mode and drive it with the string's
force at the fret position; feed the mode's velocity back to the string.
- Cost: per mode per string per sample, a 2nd-order oscillator plus the coupling. Cheap for 3-4 modes, but it
  couples the strings through the neck, so it needs the coupling stage's sleeping rule for many strings.
- Stability: needs a passive coupling check; the bridge coupling module already shows the pattern.
- Gives: the most physical result, including the neck's own ring-out and the player's grip.
- Limit: more state, more tuning, and the mode parameters must be fitted anyway. Better as a later step.

**E. Bridge coupling (existing `BridgeCoupling`) with a measured bridge admittance.** Keep the one-pole stage.
Replace the single pole by 2 modes if measurement says the bridge is not a simple mass-spring. Weights `w_i` from
string position on the bridge.
- Cost: `N` multiply-adds in and out, one filter. Cheapest coupling.
- Gives: inter-string coupling through the bridge (Weinreich prompt and aftersound). For a bass the effect is small
  (guess), so it should be measured before it is enabled.

### 1.5 Recommendation for our waveguide framework

1. **Now: B (table-driven loss from neck conductance).** It gives the dead-spot pattern per fret at zero per-sample
   cost and uses the design path that exists. It needs one measurement set: driving-point conductance at the nut and
   each fret, for one real bass (see 1.7). Without that data it cannot be tuned, so keep the default off.
2. **Next: C (modal end admittance, 2 to 3 modes per end).** Use it only if B does not reproduce the audible
   short-decay frets, or where the end admittance changes with the fret position continuously. Replaces the scalar
   `nut_reflection` and `bridge_reflection` when on; the scalars stay as the default.
3. **Later: D**, only for the player-grip and neck-ring cases.
4. Bridge coupling (E): keep the existing stage, set conductance from a measured bridge admittance, default small.

Why B first: it changes the sound where the research says it should (dead frets) with no runtime cost, reuses
`DesignTable`, and its failure mode is a wrong loss value, which is audible and easy to check against measurement.

### 1.6 Parameters and defaults

| Parameter | Meaning | Default | Status |
|---|---|---|---|
| `neck_coupling_c` | scale of `Delta alpha_k = c Re G(f_k, fret)` | 0 (off) | [guess] fit to measurement |
| `conductance_table[fret][mode]` | neck conductance per fret, per mode | none | to measure |
| `end_modes` (C) | count and `(w_m, zeta_m, r_m)` per end | 0 (scalar) | to fit |
| `bridge_conductance` | `y0` in `couple/bridge.rs` | `0.003` (existing default) | [guess] keep until measured |
| `bridge_corner_hz` | corner of bridge mass | `0` (resistive) | [guess] |
| `grip` (E) | player's grip extends decay near dead spots | off | later, from fretting |

Ranges for the coupling constant and modal ratios: **(unverified)**. Set them from the measured decay per fret
(1.7), not from this document.

### 1.7 How to test

- **Measure** on one real bass (the user's own, if available; otherwise state that no bass is in hand): driving-point
  conductance `G(f)` at the nut, at each fret, and at the bridge, perpendicular to the fretboard (impact hammer with a
  force sensor and an accelerometer, or a vibrometer; the Fleischer method). Measure the decay of each open and
  fretted note: 30-dB decay time and T60 per partial up to the 20th, at each fret, for each string. Record the
  bridge and neck pickup outputs too.
- **Against:** (a) the Fleischer decay-per-fret curve (dead spots at the same frets); (b) the Paté-style prediction
  from the isolated-string damping (measure the string off the bass with a clamped string and the same hammer test).
- **Acceptance:** for each string, the model's T60 per partial matches the measured T60 within 10 % for partials up to
  about 10 (the same bound as `docs/lm-modeling-architecture.md` 4.4); dead spots appear at the same fret within one
  fret; the conductance-decay inverse relation holds in the model (Spearman rank correlation above 0.8, guess).
- **Negative test:** with `neck_coupling_c = 0` the model must reproduce the current behaviour exactly (A/B against
  the current build).
- **Passivity test (C):** sweep `|R(e^{jw})| <= 1` over all frets and all `(r_m, zeta_m)` in range.

### 1.8 Risks

- Dead spots are instrument-specific. A table from one bass sounds like that bass only. Make it a per-model data
  table, not a generic rule.
- Measured conductance depends on the neck set, strings, and how the bass is held. Record the setup.
- The coupling constant and mode fit can overfit the one measured bass; check on a second bass if one is available.
- Modal end admittance with many modes can destabilise the loop if passivity is lost in the bilinear step. Keep the
  checks in the test suite.

---

## 2. String aging: physics, measurements, false beats

### 2.1 Physics

A used string differs from a new one in five ways, in decreasing order of acoustic evidence:

1. **Treble loss (damping).** Corrosion products and dirt in the winding gaps add internal friction in the
   windings. The loss factor rises and high-frequency partials decay faster. The loss factor is the quantity that
   matters: for a damped mode `T60 ~ 2.2/(eta f)` [known, Kinsler et al. style formula; unverified here], so a
   ninefold loss factor means a ninefold shorter decay at that frequency.
2. **Mass change.** Corrosion removes metal; dirt and oxide add some. Net direction and size are unverified in the
   literature found here.
3. **Stiffness change.** Modulus and cross-section change with corrosion pitting. Little measured data found.
4. **Tension loss (creep).** Strings lose tension over time, lowering the pitch and softening the attack. Magnitude:
   **(unverified)**.
5. **Non-uniform mass along the string or around its circumference.** Dirt, knots, uneven corrosion, or an off-centre
   core create a mass or stiffness irregularity. For a string with a symmetric cross-section the two transverse
   polarisations are degenerate. An irregularity breaks that symmetry and splits each partial pair into two close
   frequencies: the **false beat**.

Inharmonicity of a stiff string, for reference [known: Fletcher; Fletcher & Rossing 1998, *The Physics of Musical
Instruments*, 2nd ed.]: `B = pi^3 E d^4 / (64 T L^2)`. A change in E, d or T therefore changes B: B rises with
stiffness and falls with tension, so the age-driven changes move B both ways. The direction for a used string is
**(unverified)**.

### 2.2 False beats: definition and what the sources say

- A false beat is a slow beating in one partial of a single string note, from two close frequencies. Patent
  literature defines it this way and says the beat frequency grows with the partial number: the false beat frequency
  is `k` times the beat frequency at the fundamental (US 5892166, https://patents.google.com/patent/US5892166 [lit:
  search summary]). This is the scaling to test for.
- Causes given in the patent and forum literature: mass not centred, knots, and boundary conditions of the orthogonal
  modes (US 5892166; US patent family on bridge notching; a bass forum post, not verified) [lit: search summary,
  forum claims are anecdotal].
- Piano and guitar: two polarisations of one string beat when their frequencies differ (Weinreich 1977, "Coupled
  piano strings", JASA 62(6): 1474-1484 [known, not fetched]; the summary of Smith's material: "slight mistuning
  between the two planes produces beating in the decay" [lit: https://ccrma.stanford.edu/~jos/pasp04/Horizontal_Vertical_Transverse_Waves.html]).
- The bridge couples the two polarisations on a guitar string: Bank & Karjalainen as cited in an Acta Acustica paper
  (https://acta-acustica.edpsciences.org/10.1051/aacus/2020008) [lit: search summary]. Yielding terminations couple
  the two planes; rigid terminations leave them nearly independent [lit: Smith, PASP, "Coupled Horizontal-Vertical
  Waves", https://ccrma.stanford.edu/~jos/smith-nam/Coupled_Horizontal_Vertical_Waves.html, summary].
- Bank's cheaper alternative for piano: one waveguide per note plus parallel resonators on the partials where beating
  and two-stage decay are strongest. Source: "Accurate and efficient modeling of beating and two-stage decay",
  https://typeset.io/pdf/accurate-and-efficient-modeling-of-beating-and-two-stage-1xcli5evy4.pdf [lit: search
  summary; author and year unverified].
- Wound bass strings: the mass along the winding is not uniform (exposed core ends, raised mass near the saddle);
  Kemp (2020), SN Applied Sciences, https://link.springer.com/article/10.1007/s42452-020-2391-2 [lit: search summary]
  models a stiff string with varying mass per length and shows how the mass distribution sets inharmonicity. This is
  the link between mass irregularity and B.
- Remedy in the industry: replace the string (US 5892166 background).

### 2.3 Published measurements of aging

- Segura Alcaraz et al. (2024), "Evaluation of the acoustic performance of a novelty cathodic protection system
  against guitar steel strings corrosion", Heliyon 10(10): e30811, doi 10.1016/j.heliyon.2024.e30811,
  https://www.ncbi.nlm.nih.gov/pmc/articles/PMC11107199/ [lit: search snippet of the PMC text]. Strings in artificial
  sweat. Loss factor at the fundamental near 147 Hz rose from about 0.0015 (new) to about 0.0137 after 96 h
  unprotected, and about 0.0041 protected. Harmonic content degraded with corrosion. **Secondhand numbers from one
  search snippet; verify in the full article before use.** This is the only quantitative aging loss measurement
  found.
- López et al. (2015), Engineering Failure Analysis, same group: controlled corrosion alters acoustic properties
  **(unverified; not retrieved)**.
- Premier Guitar, "Bass Bench: the mystery of aging strings", https://www.premierguitar.com/bass-bench-the-mystery-of-aging-strings
  [lit: search summary]: the column argues dirt in the windings, not only corrosion, is the likely cause of high-frequency
  loss; corrosion changes magnetic behaviour (pickup response). No measurements were read.
- A Trinity College Dublin dissertation abstract (2010) found no significant dependence between stress degradation and
  corrosion of electric guitar strings [lit: search summary]. This conflicts with the sweat-test narrative; the
  conflict is not resolved here.
- A 1976 paper on steel guitar string aging (Bell Labs per the search summary; a PDF attributed to Allen appeared in the results) **(unverified; not read, the snippet was fragmentary)**.

Summary of evidence: loss increase with age is supported by one lab measurement; the mechanism (winding dirt versus
corrosion) is debated; the false-beat evidence is patent and forum text, not measurement. There is **no published
measured data set** for false beats on aged bass strings that was found.

### 2.4 Recommended model for a continuous "new to very old" control

One control `a` in [0, 1] (0 = new, 1 = very old). Each parameter has a mapping, a source, and a default. All defaults
are [guess] unless a source is given.

| Parameter | Law (guess unless noted) | Range at a = 1 | Source |
|---|---|---|---|
| Loss multiplier on the decay of partial `k` | `m_k(a) = 1 + a G (f_k / 147 Hz)^p`, `G` about 8, `p` in 0.5 to 2 (default 1) | about 9x loss at 147 Hz | G from Segura Alcaraz 2024 snippet (unverified); p guess |
| HF decay (through the loss filter's T60 curve) | `T60(f) = T60_new(f) / m(a, f)` | as above | same |
| Pitch offset (tension loss) | `-a c_t` cents, `c_t` default 3 | -3 cents | guess; creep magnitude unverified |
| Inharmonicity `B` | `B(a) = B_new (1 + 0.5 a)` | +50 % | guess; direction unverified (Kemp 2020 shows mass sets B) |
| Polarisation detune `delta_k` (false beat) | `delta_k(a) = d_max s(a) k` with `s(a) = smoothstep(0.75, 1, a)` | beat 0.2 to 1 Hz at k = 1, scaling with k | scaling from patent (US 5892166); magnitude guess |
| Polarisation coupling `eps(a)` (bridge) | `eps(a) = eps_max s(a)` | 0.02 to 0.05 | guess; Smith and Bank & Karjalainen for the mechanism |

Notes on the choices:

- The loss law is the one measured quantity. It sets the trend (more loss at high `k`), which is what the audible
  "dead treble" of an old string is.
- The pitch and B laws are small and can be on everywhere. The false-beat parameters are gated to the very-old end
  (`s(a)`), because false beats are rare and a bass that beats all the time sounds faulty.
- A single slider drives all six. Expose only `a` in the model; the mapping is fixed Rust constants, per the
  project's preset rule (`docs/lm-modeling-architecture.md` 3.4).

### 2.5 Algorithms for false beats

**F1. Parallel resonators per partial (Bank's method).** Keep the single waveguide per string. For each partial `k`
up to about 12 (bass), add two parallel 2nd-order resonators at `f_k +- delta_k / 2`, excited by the string's
output or by the same excitation, gain `g_k(a)`. Sleep the resonators (no compute) while `s(a) = 0`.
- Cost: 2 biquads per partial, about 10 flops per biquad per sample. 12 partials, 4 strings, 48 kHz: about 46 MFLOP/s,
  about 1 % of a core [calc]. Zero when `a` is below the gate.
- Stability: resonators with `|pole| < 1` (design with damping `>= 0`); passive by construction.
- Gives: the beat per partial scaling with `k`, the two-stage decay when the gains differ. Cheap. Works with the
  existing modal bank (`resonate/modal.rs`).
- Limit: the resonators are driven by the output, so the beat is not coupled to the string's own excitation the way
  a real polarisation split is. Good enough for the perceptual target.

**F2. Two-polarisation waveguide.** Two delay loops per string (horizontal and vertical planes), each with its own
loss and dispersion, detuned by `delta_k`, coupled weakly at the bridge by `eps(a)` (Smith: yielding terminations
couple the planes).
- Cost: about two string loops per note when on, which is about 2x the current per-string cost. Gate it with `a`
  as F1.
- Stability: two passive loops with `|R| <= 1` and a weak coupling `eps` is stable if the loop gains stay below 1;
  check with the existing quiet-run logic.
- Gives: the physically right two-polarisation split and coupling, including the excitation of both planes by a
  plucking hand.
- Limit: twice the state, and it doubles the risk surface for the sleeping rule.

**F3. Mass irregularity in the delay line** (a periodic or random modulation of the loop length by a
partial-dependent amount). Simple, but it produces modulation sidebands rather than paired partials. Not
recommended.

### 2.6 Recommendation

1. Implement the age control `a` with the loss, pitch, and B laws (Section 2.4). Cost: the T60 curve and retune
   path already exist. Cheap and safe. Test against the measured loss factor (Section 2.7).
2. For false beats, implement **F1** (parallel resonators, gated by `s(a)`). It is cheaper, simpler and easier to
   tune than F2, and it gives the required `k`-scaling.
3. Implement **F2** only if F1 sounds wrong (for example, if the beat must follow the pluck's plane). Keep it
   behind the same gate.

### 2.7 How to test

- **Loss law:** measure the 30-dB decay and T60 per partial on a set of strings at several known ages (the user's
  own strings, a new set aged in a controlled way, or the Segura Alcaraz protocol if their full text can be
  obtained). Fit `G` and `p`. Acceptance: model T60 within 15 % of the measured per-partial T60 for the aged set
  (looser than the end-admittance bound, because the aging data are few).
- **False beats:** from a recording of an old string note, track each partial's beat frequency (Hilbert envelope or
  a partial tracker). Acceptance: the beat frequency is proportional to `k` within 10 % (the patent scaling), and the
  beat is absent for `a < 0.75`. No public recording of an old-string false beat was found; this needs our own
  recordings or a known dataset (check `docs/instrument-datasets.md`).
- **Perception:** an A/B listening test at three ages (new, mid, very old) with the false beats on and off. Only
  after the measurements above are passed. Blind, with a few listeners, to confirm the gate.
- **Regression:** `a = 0` must give the same output as the current build (bit-exact or within float tolerance).

### 2.8 Risks

- The aging numbers rest on one lab measurement (sweat) and on forum and patent text. Treat the mapping as a
  placeholder until a measured set exists.
- False beats can sound like a detuned unison, or like a fault. Gating to the very-old end and making the gate an
  explicit parameter limits the risk.
- The false-beat magnitude depends on how the strings were wound and on the bass's setup. Keep the defaults modest.
- A continuous slider mixes loss, pitch and beating; users may hear a single change where three things moved. Keep
  the laws separable in tests.

---

## 3. Prioritised implementation plan

Effort in rough engineer-days (guess). Each step has a test gate; do not start the next step before the gate passes.

| Step | What | Unlocks | Effort | Gate |
|---|---|---|---|---|
| 0 | Measurement plan: one bass (conductance at nut, frets, bridge; decay per fret; string T60 per partial), a set of strings at known ages. Requires the user to supply instruments. | Every data-driven parameter | 3-5 days incl. setup | Data files in repo, documented setup |
| 1 | Age control `a` in the string parameters: loss, pitch and B laws (Section 2.4). Constants in Rust. | "Old string" sound without false beats | 1-2 | `a = 0` bit-exact; loss law within 15 % of measured T60 |
| 2 | Neck-conductance loss table per fret (Option B), off by default | Dead spots per fret and partial, zero per-sample cost | 3-4 | T60 per partial within 10 % at each fret; dead spot at the same fret |
| 3 | False-beat layer F1, gated by `s(a)` | False beats on very old strings | 2-3 | Beat proportional to `k` within 10 %; off below gate |
| 4 | Modal end admittance (Option C), 2-3 modes per end, replacing scalars when on | Continuous end admittance, fret-dependent sustain | 4-6 | `|R| <= 1` sweep; decay per fret as step 2 or better |
| 5 | Bridge coupling from measured bridge admittance (existing stage) | Inter-string bridge coupling calibrated | 1-2 | Two-string beating and aftersound match measured bridge |
| 6 | Two-polarisation waveguide (F2), only if step 3 fails the listening test | Physical plane split and coupling | 5-8 | Passivity under gating; listening test |
| 7 | Neck as a modal oscillator with the string (Option D) | Player-grip and neck ring-out | 6-10 | Later; decide after step 4 |

Ordering rationale: steps 0-1 are cheap and reversible; step 2 gives the most audible physics for the least runtime
cost; steps 3-4 add the two harder effects; 6-7 are only for a clear need.

Per-sample budget for the whole plan (calc, 4 strings, 48 kHz): steps 1-2 about 0 %; step 3 about 1 % of a core
when on; step 4 well under 1 %; step 6 about 2x the string cost when on. The `docs/lm-modeling-architecture.md` budget
(up to about 25 % of a core per instance) is not at risk from this plan.

---

## 4. Open questions for the user

1. Which bass(es) do we model and measure? Dead spots are per-instrument; the table in step 2 needs one real bass
   (and ideally a second to check it).
2. Is a bass in hand for the conductance measurement (hammer or vibrometer), or should step 0 wait?
3. Do we accept "the age slider changes loss, pitch and B together" as the product behaviour, or should the slider be
   split?
4. Should false beats be on by default at the very-old end, or off until the user turns them on? Recommendation: off
   by default at `a = 1` until the listening test passes.
5. Are there recordings of old strings (the user's own) for the false-beat test?

---

## 5. Sources

- Fleischer, H. & Zwicker, T. (1998). Mechanical vibrations of electric guitars. Acta Acustica united with Acustica
  84(4): 758-765. [cited in search results; abstract not retrieved]
- Fleischer, H. (1999). Investigating Dead Spots of Electric Guitars. Acta Acustica united with Acustica 85(1).
  https://www.ingentaconnect.com/contentone/dav/aaua/1999/00000085/00000001/art00020 [search summary]
- Fleischer, H. (1999). Dead Spots of Electric Basses I: Vibrations. https://www.unibw.de/lrt4/veroeffentlichungen/1999_2_basses_i-vibrations.pdf [search summary]
- Fleischer, H. (2000). Dead Spots of Electric Basses II: Diagnosis (2nd ed.), Beiträge zur Vibro- und Psychoakustik 1/00. https://www.unibw.de/lrt4/veroeffentlichungen/2000_1_basses-_ii-diagnosis.pdf [summary]
- Fleischer, H. (2001). Schwingungen von E-Gitarren (monograph). https://www.rz.unibw-muenchen.de/lrt4/veroeffentlichungen/2001_2_schwingungen_egitarren.pdf [summary]
- Acoustical Society of America, 137th meeting press summary (Fleischer). https://acoustics.org/pressroom/httpdocs/137th/fleischer.html
- Paté, A., Le Carrou, J.-L. & Fabre, B. (2014). Predicting the decay time of solid body electric guitar tones. JASA, doi 10.1121/1.4871360. https://hal.archives-ouvertes.fr/hal-01461740/ [abstract]
- Le Carrou, J.-L., Paté, A. & Chomette, B. (2019). Influence of the player on electric guitar tones (JASA). https://hal.sorbonne-universite.fr/hal-02495624 [summary]
- ISMA 2017, paper 71 (neck and bridge admittance measurements). https://isma2017.cirmmt.mcgill.ca/proceedings/pdf/ISMA_2017_paper_71.pdf [summary]
- Jasiński, P., Oleś, M., Tokarczyk, M. & Pluta, P. (2021). On the Audibility of Electric Guitar Tonewood. Archives of Acoustics 46(4): 571-578, doi 10.24425/aoa.2021.138150. https://journals.pan.pl/Content/121810/PDF-MASTER/aoa.2021.138150.pdf [summary]
- Merchel, S., Altinsoy, M. E. & Olson, D. (2019). Guitar quality, steel-string acoustic (JASA). https://tu-dresden.de/ing/elektrotechnik/ias/aha/ressourcen/dateien/professur/publikationen/Merchel2019jasa-Guitar_Quality.pdf [summary]
- Segura Alcaraz et al. (2024). Evaluation of the acoustic performance of a novelty cathodic protection system against guitar steel strings corrosion. Heliyon 10(10): e30811, doi 10.1016/j.heliyon.2024.e30811. https://www.ncbi.nlm.nih.gov/pmc/articles/PMC11107199/ [snippet; numbers to verify]
- López et al. (2015). Engineering Failure Analysis. [not retrieved; unverified]
- Premier Guitar, Bass Bench: The mystery of aging strings. https://www.premierguitar.com/bass-bench-the-mystery-of-aging-strings [summary]
- US Patent 5,892,166, Wound strings for musical instrument (false-beat definition). https://patents.google.com/patent/US5892166 [summary]
- Kemp, J. (2020). On inharmonicity in bass guitar strings with application to taper (SN Applied Sciences; title as indexed by the search, authorship from the summary). https://link.springer.com/article/10.1007/s42452-020-2391-2 [summary]
- Smith, J. O. III, Physical Audio Signal Processing: "String Coupling Effects" and "Coupled Horizontal-Vertical Waves". https://www.dsprelated.com/freebooks/pasp/String_Coupling_Effects.html ; https://ccrma.stanford.edu/~jos/pasp04/Horizontal_Vertical_Transverse_Waves.html [summary]
- Bank, B. (year unverified). Accurate and efficient modeling of beating and two-stage decay. https://typeset.io/pdf/accurate-and-efficient-modeling-of-beating-and-two-stage-1xcli5evy4.pdf [summary]
- Acta Acustica (2020), paper on guitar string polarisation and bridge coupling (citing Bank & Karjalainen). https://acta-acustica.edpsciences.org/10.1051/aacus/2020008 [summary]
- Weinreich, G. (1977). Coupled piano strings. JASA 62(6): 1474-1484. [known; not fetched]
- Fletcher, N. H. & Rossing, T. D. (1998). The Physics of Musical Instruments, 2nd ed. [known; not fetched]
- Karjalainen, M., Välimäki, V. & Tolonen, T. (1998). Plucked-string models: from the Karplus-Strong algorithm to digital waveguides and beyond. Computer Music Journal 22(3). [known; cited in repo doc]
