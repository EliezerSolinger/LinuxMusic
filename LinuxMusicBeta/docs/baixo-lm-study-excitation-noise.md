# Baixo LM: study of finger, pick, slap and noise excitation

Status: research and design study, no code changed. Date: 2026-12-14.
Scope: the excitation side of the physical bass model (`crates/lm-modeling/src/excite/{pluck,pick,slap}.rs`, the
bench in `crates/lm-plugins-modeling/examples/bass_precision_v0.rs`), against the IDMT-SMT-Bass aggregates in
`docs/baixo-lm-reference-measurements.md` and the architecture in `docs/lm-modeling-architecture.md`.

Citations are inline as (author, year, title, URL). Facts taken only from search snippets or abstracts are marked
"(snippet)". Facts that come from project memory or general knowledge without a source are marked "(unverified)".
Numbers computed here from the code constants are marked "(calc)".

---

## 0. Summary

1. **The brightness gap is a time-shape problem, not a pad-width problem.** The 12 mm pad low-pass is at about
   5.9 kHz for E1 and 14 kHz for G2 (calc, section 1.3). Partials 8 to 20 of E1 sit at 330 to 820 Hz, far below
   that. A spatial average over the pad cannot darken them. What darkens a real finger pluck is the length of its
   force pulse: a pull that lasts tens of milliseconds has little energy above a few hundred hertz. The lab data
   agree: fingerstyle has a steeper partial tilt (-2.17) than picked notes (-1.23) (measurements doc, section 2).
   Our fingertip pulls for 10 to 50 ms, but it maps louder notes to the *shorter* pulls. The harp study measured the
   opposite (louder means longer sticking). Recommendation: re-map and sweep the sticking time (section 1.5).
2. **The pick "rise" comparison is not like for like, and our 3.8 ms is at the estimator's floor.** The 10 to 90 %
   rise of a 5 ms RMS envelope of an instantaneous step is 0.8 x 5 ms = 4.0 ms (calc). Our 3.8 ms is therefore the
   window's own ramp. The recorded figure needs the same estimator on the same notes. The "about 22 ms" for picks
   does not appear in the reference doc. Its pick rise column (peak minus onset, 20 ms RMS) has a median of about
   82 ms, and its pick transient column is 24 to 91 ms (section 2.3). Re-measure before tuning anything (P1).
3. **Slap impedance is already per string in the bench, but not in the library defaults.** `voice_params` sets
   the thumb, hook and fret impedances to the open-string `sqrt(T mu)` of the string set. The library defaults
   (`FretParams` 1.5, `PluckParams` and `PickParams` 0.5 kg/s) are flat. Any caller that does not override them
   gets a flat value. Along a fretted string `sqrt(T mu)` does not change (calc, section 3.4), so one value per
   string is correct.
4. **Fret contact: keep the implicit Hunt-Crossley law.** It is passive and stable (already the design). Add the
   second polarisation for slaps only if the bass waveguide runs two polarisations (open question Q2).
5. **Noises are cheap to add and are the main missing layer.** Wound-string squeak, fret slide and finger lift can
   be built from one friction element on a periodic surface, driven by slide speed. The IDMT recordings cannot be
   shipped as transient tables (licence conflict noted in the measurements doc, section 7). So the noise must be
   synthesised, not sampled.

Priority list with efforts and audible gains is in section 8.

---

## 1. Finger pluck

### 1.1 Physics

A plucking finger does four things in order. The literature describes them as a *preparation* stage (the finger
sits above the string), *pressure* or *sticking* (the finger and string move together and the string is pulled
out of line), and *slipping* (the string slides over the finger's surface), followed by free vibration after
*release*. Perez-Carrillo (2019) uses this scheme, locating contact and release from the peaks and valley of the
fingertip's X velocity (snippet, Frontiers abstract and text). Chadefaux, Le Carrou, Wanderley, Fabre and Daudet
(2012) measured the same phases on the harp with markers and high-speed video, and gave the phase durations below
(Chadefaux et al., 2012, "Experimentally based description of harp plucking", https://www.institut-langevin.espci.fr/IMG/pdf/2012_experimentally_based_description_of_harp_plucking.pdf):

| Instrument | Sticking | Slipping | Source |
|---|---|---|---|
| Concert harp (10 players, one string) | about 250 ms | about 3 ms | Chadefaux et al., 2012 |
| Harpsichord plectrum | about 150 ms | about 8 ms | cited in Chadefaux et al., 2012 |
| Guitar synthesis, typical values used | about 15 ms | about 0.4 ms | cited in Chadefaux et al., 2012 |

Other points from the same paper:

* The angle of attack (the initial direction of the finger's movement, in the sticking phase) was between 7 and 43
  degrees across players. It decreases during slipping. The release state fixes the free vibration: displacement
  at release of 0.5 to 7 mm and release speeds of 0.2 to 5 m/s, with 15 to 37 % of the kinetic energy in the string at the
  end of slipping (Chadefaux et al., 2012, the energy estimates in their section on initial conditions).
* Loudness and duration: "the higher the loudness, the longer the plucking" (Chadefaux et al., 2012). This is
  harp data, one string, so it is a trend to test, not a bass law.
* The angle matters for timbre. Woodhouse (2004), "Plucked guitar transients: comparison of measurements and
  synthesis", Acta Acustica 90, 945 to 965 (metadata from search only, full text not read), found that the plucking angle changes the spectrum of the body acceleration. Its secondary
  citations say a pluck perpendicular to the top plate gives a strong, quickly decaying tone (snippet).
* Pluck position and the comb: the comb of a finger at position beta has notches at harmonics n = k / beta
  (Smith, "Ideal plucked string", Physical Audio Signal Processing, https://ccrma.stanford.edu/~jos/pasp/Ideal_Plucked_String.html).
  The fitted beta for fingerstyle is 0.090 with IQR 0.005 to 0.16 (measurements doc, section 2): essentially
  unresolved, so the comb cannot be the main brightness control.

Why fingerstyle is dark, candidates (not all proven):

* **Long force pulse.** A pull of 10 to 50 ms has its spectrum concentrated below about 100 to 300 Hz. This is the
  leading candidate, and it is testable (section 1.5).
* **Slow slip.** A 3 ms slide-off (the current value) is a slow release. Chadefaux's guitar value is 0.4 ms. The
  slip sets the high-frequency content of the free release.
* **Flesh damping and compliance.** The fingerpad is rate-dependent and viscoelastic. Jindrich et al. (2003),
  Journal of Biomechanics, found that pad force depends on loading rate, with a nonlinear viscoelastic fit beating a
  linear one (snippet, search results only). Quantitative flesh stiffness for a bass fingertip was not found.
* **Pickup and polarisation.** Magnetic pickups are velocity sensors and most sensitive to motion along the pole
  axis (Guadagnin et al., 2017, "Analytical modeling and experimental characterization of a magnetic pickup for
  electric guitar", AES e-library 19201, https://www.aes.org/e-lib/browse.cfm?elib=19201, snippet). A finger that
  pulls mostly across the pole axis is partly invisible to the pickup. This could explain some of the darkness.
  It is a hypothesis to test with the pickup model, not a result.
* **Nail vs flesh** (unverified): a nail contact is harder and brighter; players in fingerstyle use the flesh.
  No measurement found.
* **Rest vs free stroke** (unverified, general classical-guitar pedagogy): a rest stroke ends on the adjacent string
  and adds a second contact. Not relevant to bass fingerstyle as recorded in IDMT, which is free-stroke by default.

### 1.2 Current model (what exists)

`PluckParams::fingertip()` (`pluck.rs`): a 12 mm pad, Hertz flesh `F = k x^1.5` with `k = 1e5` and a damping of
2 N s/m, a sliding pad (`pad_speed` 0.04 to 0.2 m/s, `pad_travel` 2 mm), a 4 ms engagement and a 3 ms slide-off.
The contact is solved implicitly with the string's own read-back (`ContactState`), so it is stable and passive.
The pad's force reaches the string through a running mean over `tau = w / c` (calc: 0.17 ms for E1, 0.07 ms for G2).

Measured against IDMT fingerstyle, partials 8 to 20 are about 8 dB too bright (recorded -45.7 dB, ours -37.1 dB,
from the task brief; `bass_precision_v0 --measure` is the bench).

### 1.3 The pad averaging is too short to matter (calc)

`c = 2 L f0` with `L = 0.8636 m` (`BASS_SCALE_M`):

| String | f0 | c | tau for 12 mm | first zero 1/tau |
|---|---|---|---|---|
| E1 | 41.2 Hz | 71 m/s | 0.17 ms | 5.9 kHz |
| G2 | 98.0 Hz | 169 m/s | 0.07 ms | 14 kHz |

Partials 8 to 20 of E1 are 330 to 824 Hz. The pad averaging passes them almost unchanged. So the 8 dB cannot come
from the pad width. Either widen the pad only if a measurement says so (no source found), or change the pulse
duration.

### 1.4 Candidate models

| Model | Physics | Cost per sample | Stability with a waveguide | Notes |
|---|---|---|---|---|
| A. Prescribed raised-cosine pulse (current point pluck, `pluck.rs` default) | Force shape fixed, comb for position | negligible | trivially stable | Cannot model release or slip. |
| B. Stiff-tip drag (pick-style, `pick.rs`) | Spring tip drags, slips off | low | implicit, stable (`PickCore`) | Good for sharp contacts; too snappy for finger. |
| C. Compliant pad (current fingertip, `pluck.rs` pad) | Hertz pad, damped, sliding | low to medium | implicit with `ContactState`, passive | Best match to the physics; needs the sticking-time mapping right. |
| D. Passive scattering junction (Evangelista and Smith, 2010, "Structurally Passive Scattering Element for Modelling Guitar Pluck Action", DAFx-10, https://dafx.de/paper-archive/details/gRgxA2XugKVViFx_I_4gOg, abstract only) | Scattering junction with finger compliance as a spring, or driving impedances, plus nonlinear "feathering" compliance | low | designed passive for fixed-point waveguides | Same family as C in the abstract. Full text not read. Worth reading before adding feathering. |
| E. Eckerholm and Evangelista touch string (2008, "The PluckSynth touch string", DAFx-08, https://dafx.de/paper-archive/details/XJTIoSIXj3qqer3WzLlEHQ, abstract only) | Balanced finger perturbation on the waveguide; corrects an inconsistency in Cuzzucoli and Lombardo | low | balanced form is passive | Alternative formulation of C. |

Recommendation: keep C. The formulation is already implicit and passive. The problem is the *parameters and their
mapping*, not the structure. Read D before adding any feathering.

### 1.5 Parameters, defaults, and tests

Current defaults (`PluckParams::fingertip()`):

| Parameter | Value | Note |
|---|---|---|
| `pad_width_m` | 0.012 m | Keep; it matters for the attack's broadband content only. |
| `pad_speed` | [0.04, 0.2] m/s at velocity 0 and 1 | Sets sticking time (see below). |
| `pad_travel_m` | 0.002 m | Pull distance. |
| sticking time (calc) | 50 ms at velocity 0, 10 ms at velocity 1 | Inverse of louder means shorter. |
| `pad_engage_s` | 0.004 s | |
| `pad_release_s` | 0.003 s | Guitar synthesis uses about 0.4 ms (Chadefaux et al., 2012). |
| `flesh_stiffness`, `flesh_exponent`, `flesh_damping` | 1e5, 1.5, 2.0 | No measured source (unverified). |

Proposed changes, in this order:

1. **Re-map the gesture.** Make the pull *travel* scale with velocity and keep the sticking time at roughly 15 to 40
   ms, or let it grow with velocity. This follows the harp observation that louder plucks are longer (Chadefaux
   et al., 2012). Expect the largest change in the 8 to 20 partials.
2. **Sweep the release.** `pad_release_s` in {0.4, 1, 2, 3} ms, measuring partials 8 to 20 relative to 1 to 3.
3. **Sweep the sticking time** at fixed travel, in {10, 20, 30, 50} ms. The target is -45.7 dB for 8 to 20
   against 1 to 3, and the fingerstyle partial tilt of -2.17 (IQR -2.90 to -1.58).

Tests against data (all on IDMT fingerstyle, E1 to G2, frets 0 to 12, from the bench):

* Partials 8 to 20 relative to 1 to 3: target -45.7 dB (median). Pass if within 2 dB.
* Partial tilt (ln A per ln n): target -2.17 (IQR -2.90 to -1.58).
* Rise (peak minus onset, same estimator as the measurements doc): fingerstyle median about 46 ms (per group, range
  20 to 250 ms). Use the same estimator for both sides (see section 2.3).
* Pluck-position fit: report `pluck_fit_db` with beta. Do not tune beta to match the fingerstyle fit, which is not
  resolved (IQR 0.005 to 0.16).

Risks: a long sticking time gives a slow onset, which can read as a pad and not a pluck; check the onset estimator
(`attack()` in the bench) for the 2 % point. A velocity-to-travel mapping changes loudness, so recalibrate against
`PRECISION_RIG` (the bench's 1 V = 0 dBFS line).

---

## 2. Pick (plectrum)

### 2.1 Physics

A plectrum is a stiff, thin bar with a tip that bends. Perng, Smith and Rossing (2010, "Physical modeling of a
harpsichord plectrum", DAFx-10, https://www.dafx.de/paper-archive/2010/DAFx10/PerngSmithRossing_DAFx10_P93.pdf) model
the plectrum as a clamped thin bar with Young's modulus and second moment of inertia, and solve its bending during
the contact. Le Carrou et al. (2013), SMAC, p. 155 to 160
(https://www.lam.jussieu.fr/Membres/Castellengo/publications/2013a_Le%20Carrou-SMAC_p.155-160.pdf, snippet) filmed
the harpsichord plectrum and found that a model taking account of the changing cross-section at the tip gives
predictions close to the measurements. Both are harpsichord quills, not guitar or bass picks, but the physics
(sticking, slipping, bending tip) is the same.

Phases (Chadefaux et al., 2012 as above): sticking (the pick drags the string at its own speed), then slipping
(the string slides off the tip). Plectrum values: about 150 ms sticking and 8 ms slipping for the harpsichord; 0.4
ms slipping and 15 ms sticking for the guitar synthesis cited there.

Pick stiffness, thickness, and angle (unverified in the literature I found; no measurement located):

* Stiffness sets how much the tip sags under load. A soft pick is a spring in series with the string (our
  `stiffness` parameter), which gives a softer, slower pulse. A stiff pick gives a faster one.
* Thickness sets the stiffness and the tip shape. Angle sets whether the tip rolls off (slow release) or snaps (fast
  release). Our `angle` gesture already maps to the release time.

### 2.2 Current model

`PickParams::bass_pick()` (`pick.rs`): travel 0.8 mm, drag speed 0.06 to 0.4 m/s (velocity 0 to 1), release from
30 us (angle 0) to 3 ms (angle 1), tip stiffness 4e4 N/m, engagement 0.5 ms. The bench uses `ANGLE = 0.6`.

### 2.3 The attack comparison (what the numbers actually mean)

There are two different rise estimators in the repository:

* `docs/baixo-lm-reference-measurements.md` (bass_reference.rs): onset is the first point of a 20 ms RMS envelope
  above 2 % of the peak; rise is peak minus onset. Pick (PK) rise values per group are 64 to 160 ms, median about 82
  ms (calc from the table in section 5). Fingerstyle (FS) is 20 to 250 ms, median about 46 ms. Slap thumb (ST) is about 10 ms.
* `bass_precision_v0.rs` `attack()`: onset at 2 % of the peak of a 5 ms RMS envelope; rise is the 10 to 90 % time.
  This is the number that produced the 3.8 ms.

The "about 22 ms" recorded pick attack in the brief does not appear in the reference doc under either definition
(the nearest value is the PK transient column, 24 to 91 ms). Either it comes from a run not in the repo, or a
different column. Resolve this before tuning (P1).

Why 3.8 ms is the floor. A step in power, read through a moving window of length w, rises linearly over w. Its
amplitude is the square root, so the 10 % and 90 % points are at 0.01 w and 0.81 w. The 10 to 90 % time is 0.8 w.
For w = 5 ms that is 4.0 ms (calc). Our 3.8 ms is therefore indistinguishable from an instantaneous attack. The
pick is not "too snappy" by the measurement in this sense. It is at the estimator's resolution, so the test cannot
see its shape.

What a real attack lengthens, in principle: the drag (sticking) phase, which our model makes 2 to 13 ms (calc: 0.8
mm at 0.4 and 0.06 m/s). The plectrum data above are 8 to 150 ms sticking. The guitar synthesis value is 15 ms. So
our drag is short, and it becomes shorter for louder notes, which is the opposite of the harp trend.

Pickup: a magnetic pickup responds to string velocity (Guadagnin et al., 2017, as above; and the Russell physics
notes on pickups, snippet), so the measured attack is the velocity envelope and is sharper than a displacement one.
The model's pickup block (`pickup/magnetic.rs`) should be checked for this.

### 2.4 Candidate models

| Model | Cost | Stability | Notes |
|---|---|---|---|
| A. Spring tip drag (current) | low | implicit, stable | Right structure. Mapping is wrong for attack. |
| B. Bent-bar plectrum (Perng et al., 2010) | medium to high (modal or FD bar) | needs implicit coupling | Physical stiffness and sag; overkill for the first pass. |
| C. Spring tip with a sticking law tied to speed and stiffness | low | same as A | Recommended: keep A and map travel, speed and stiffness to a longer sticking time. |

### 2.5 Recommendation and parameters

1. Keep the spring-tip model. Re-map so that sticking is 8 to 15 ms at all velocities. Make the drag *travel* grow
   with velocity (keep speed about 0.05 to 0.08 m/s for 0.8 mm) instead of speed growing with velocity.
2. Keep the snap release for angle 0 (30 us) and the roll-off for angle 1 (3 ms), but add a mid value of about 0.3
   to 0.6 ms for the typical angle (`ANGLE` 0.6), to match the guitar slip value of 0.4 ms.
3. Stiffness: test 2e4, 4e4, 1e5 N/m against the rise and the high-frequency attack level.

Tests: the same estimator on both sides (10 to 90 % of the 5 ms RMS, and the reference's peak-minus-onset); the
high-frequency attack level in the bench (1 to 10 kHz, 50 ms after onset); pickup voltage at velocity 0.7 (the
calibration target of about 0.6 V in the bench).

Risks: a longer drag at the same travel is a slower pick and a softer sound; check the loudness target after the
change. The measurement is pooled over three pickup positions, so the attack has pickup colour in it.

---

## 3. Slap and pop

### 3.1 Physics

Slap: the thumb strikes the string toward the fingerboard (a hammer-like impact), and the string then bounces on the
frets. Pop: a finger hooks the string, pulls it away from the fingerboard and releases it, so the string snaps back
onto the fret. Both produce short, bright collisions that the string sees as a nonlinear unilateral constraint.

Measurements (electric bass):

* Issanchou, Le Carrou, Touzé, Fabre and Doaré (2018), "String/frets contacts in the electric bass sound:
  Simulations and experiments", Applied Acoustics 129, 217 to 228. The model is a modal string with a regularised
  contact force, unconditionally stable, with a weak coupling to the structure. Simulation and measurements agree
  for increasing amplitude, and the study includes both polarisations and a tuning parametric study (abstract
  and ISMA version below).
* Issanchou, Le Carrou, Touzé, Fabre and Doaré (2017), "String / Fretboard Interaction in Electric Basses:
  Simulations and Experiments", ISMA 2017, https://perso.ensta-paris.fr/~touze/PDF/ISMA_2017_paper_15.pdf (the
  only the abstract was extractable; the URL redirects to https://perso.ensta.fr/~touze/PDF/ISMA_2017_paper_15.pdf).
  The modal approach is from Issanchou, Bilbao, Le Carrou, Touzé and Doaré (2017), Journal of Sound and Vibration
  393, 229 to 251.
* Rank and Kubin (1997), "A waveguide model for slapbass synthesis", ICASSP 1997,
  https://www2.spsc.tugraz.at/people/franklyn/ICASSP97/pdf/author/ic970443.pdf (snippet). Thumb-knuckle impact
  plus a separate strong pluck, with amplitude limiting at the frets. This is the same architecture as our slap.
* IDMT tables (measurements doc): slap-thumb (ST) rise about 10 ms (median), transient 16 to 123 ms; slap-pluck (SP)
  rise 14 to 32 ms. Use the same estimator as in section 2.3.

### 3.2 Fret contact: penalty, Hunt-Crossley, and the stable forms

* Bilbao and Torin (2014), "Numerical simulation of string/barrier collisions: the fretboard", DAFx-14,
  https://www.dafx14.fau.de/papers/dafx14_stefan_bilbao_numerical_simulation_of_s.pdf (full text read). A penalty
  potential `Phi = K d^alpha` acting on the string. For a finger tap they use `K = 1e10`, `alpha = 2.3`, a sample
  rate of 88.2 kHz, and report spurious penetration below 1e-9 m. Larger K gives less penetration but more Newton
  iterations.
* Bilbao, Torin and Chatziioannou (2014), "Numerical modeling of collisions in musical instruments",
  arXiv:1405.2589, https://arxiv.org/abs/1405.2589 (abstract read). A Hamiltonian formulation with a power-law
  potential, with stability from energy conservation or dissipation, and bounds on spurious penetration.
* Chatziioannou and van Walstijn (2015), arXiv:1501.01493, https://arxiv.org/pdf/1501.01493 (snippet). Power-law
  contacts as the usual penalty form in musical acoustics, with impact friction added through the Hunt-Crossley
  model (Hunt and Crossley, 1975, as cited there).
* Our `FretContact` is exactly this family: `F = K d^p (1 - alpha v)` with `K = 1e7`, `p = 1.5`, `alpha = 0.5`, a gap
  of 1.2 mm, solved implicitly with the string admittance, substepped twice. It is passive by construction (the
  damping term is one-sided). This is the right choice; keep it.

### 3.3 Impact and the thumb

The thumb is a heavy, stiff impact. The hammer law (`hammer.rs`, Stulov-type felt) is the piano case. For the thumb
the same machinery applies with bass-appropriate numbers (thumb mass, stiffness, speed `THUMB_V` 0.2 to 0.55 m/s in
the bench, which is far below the 0.8 to 4 m/s default; this was lowered to fit the pickup calibration, so it is not
a physical value). No thumb data were found. Treat the thumb parameters as unverified.

### 3.4 String impedance per string (calc)

`sqrt(T mu)` for a string of constant tension and mass per length is constant along the string, independent of
fret (length cancels). The bench's `impedance_at(scale, hz) = T / (2 L f)` is therefore right to use the open-string
pitch, provided the string set's `mu` is per string (it is, from the gauge). So the statement "the slap uses a flat
impedance" is true of the library defaults only. `voice_params` in the bench passes the per-string value to the
thumb, hook and fret. Make the library's defaults take the value from the caller, or take it from `StringSet`
inside the slap constructor, so a caller cannot forget.

### 3.5 Recommendation and parameters

1. Keep `FretContact` (Hunt-Crossley, implicit). Check the penetration at the bench's sample rate (48 kHz): it must
   stay small compared to the gap. Bilbao and Torin used 88.2 kHz and a K of 1e10 for a finger; ours is 1e7 for a
   fret, so the penetration should be checked, not assumed (P5).
2. Make the fret gap per fret: `gap_m` from the fret height above the rest position, not one constant. Fret height
   is unverified for the Precision; use a typical bass value (unverified) and tune against ST and SP rise and
   transient.
3. Two polarisations: only if the string model has them (open question Q2). Issanchou et al. (2018) include both
   polarisations and find the agreement is good with them.

Tests against data: ST and SP rise and transient (IDMT table); the high-frequency attack level in the bench
(1 to 10 kHz, 50 ms after onset); penetration below 1e-6 m of the gap at every velocity; energy non-increasing
across a slap (a unit test, not data).

Risks: the Hunt-Crossley exponent and stiffness are fitted, not measured for basses (unverified). A stiff contact
at a low sample rate can ring; the oversampling (`oversample` 2) is the guard.

---

## 4. Noises

### 4.1 Wound-string squeak

Mechanism: a fingertip slides along a wound string. The winding is a helix of wire. The fingertip catches each
winding, so the friction force has a periodic component at the winding's spatial period `p`. Practitioner sources
say the squeak is many micro-plucks running together, caused by the callus catching each winding (Niedt, "Tech Tip:
String Squeaks", https://douglasniedt.com/Tech_Tip_String_Squeaks.html, practitioner, not measured). There is no
acoustic measurement in the sources I found; a Polish acoustics paper on string friction at the saddle (Archives of
Acoustics, 2019) is a different contact.

The frequency law, from the physics (calc): `f = v / p`, with `v` the slide speed and `p` the winding pitch. The
winding pitch of a bass roundwound is not in the repo (unverified). For a pitch of 0.25 mm (unverified guess), slide
speeds of 0.1 to 0.5 m/s give 400 Hz to 2 kHz, which matches the squeak band described by practitioners.

Physical model options:

| Model | Physics | Cost | Stability | Notes |
|---|---|---|---|---|
| S1. Friction element on a periodic surface (stick-slip) | `F = mu(v_rel) N` with `mu` modulated by a winding profile `g(s) = A sin(2 pi s / p)` | low | implicit contact, same as the pad, passive if the friction is dissipative | Gives the periodic force; the squeak appears from the stick-slip. |
| S2. Elasto-plastic friction (Serafin, Avanzini and Rocchesso, 2003, "Bowed string simulation using an elasto-plastic friction model", SMAC 2003, https://air.unimi.it/retrieve/dfa8b99e-e58d-748b-e053-3a05fe0a3a96/serafin_smac03.pdf; Willemsen, Bilbao and Serafin, 2019, DAFx-19, https://vbn.aau.dk/files/310482246/DAFx2019Willemsen.pdf) | a friction model with memory for stick-slip | medium | implicit schemes exist for stiff strings | Over-specified for a squeak; use S1 unless the bow-like stick-slip is needed. |
| S3. Micro-pluck train at the winding pitch | one short pluck per winding, rate `v / p`, amplitude from the friction | low | non-physical but passive if each pluck is passive | Easiest; sounds close to the practitioner description. |

Recommendation: S3 first (cheap, audible), then S1 if the squeak needs the right phase relation to the string. Drive
both from the fretting hand's slide speed (the change in fret position per second). Gain: from the normal force of
the finger (pressure). Spectrum: band-limited noise with a centre at `v / p`, width about `v / p`.

Tests: no data in the repo. Recordings of a sliding finger on a roundwound string at known speeds would give the
centre frequency directly. Until then, the test is perceptual, and a numeric check that the centre frequency scales
with slide speed.

### 4.2 Fret noise when changing notes

A string that slides over a fret during a glissando rubs on the fret. The contact is the same unilateral contact as
the slap, but with a light force and a sliding friction. The "finger-stopped" condition needs an additional
collision model (Bilbao and Torin, 2014, DAFx-14, as above). Our `FretContact` has no friction term.
Options: add a tangential friction element at the fret (dry friction, implicit), or drive a short band-limited
noise burst at each fret crossing, from the slide speed. The second is cheaper, and the physical friction is a
later refinement (P6).

### 4.3 Finger landing and lifting

Landing: the finger comes down on the string and stops it. That is a mass-spring impact on the string at the
finger's position. Lifting: the finger releases the string and the release is the dashpot already in
`pluck.rs` (`release_damping`, `release_s`). The thumps themselves are the hand's mass hitting the body or
the string; the mechanical noise is a short transient, which the current `Hybrid` transient can supply if
synthesised (section 4.6).

### 4.4 String-to-string muting noises

A muted or damped string touching its neighbour (palm mute, a finger on the next string) is a contact between two
strings. Model: a damper contact on the string with a dashpot (`palm_mute`, `release_damping`). The noise is the
contact's clatter, which is low. Treat as a damper plus a short band-limited noise at the damper's engagement.

### 4.5 Ghost notes

A ghost note is a muted, almost unpitched strike. In the model: a pluck at velocity 0 with the palm dashpot held. The
IDMT MU technique (T60 of partial 1 about 7 s vs 15 s for FS; measurements doc, section 2) gives the damped decay.
The attack is a pluck at low velocity, which needs no new physics.

### 4.6 Control mapping

| Noise | Driven by | Parameter |
|---|---|---|
| Squeak (S3, S1) | fretting hand slide speed (fret per time), finger pressure | centre `v / p`, gain `pressure` |
| Fret crossing | fret change event, slide speed | burst length, gain |
| Finger landing | note-on velocity | transient gain |
| Finger lift | release event | `release_s`, gain |
| Muting clatter | palm control | damper gain |
| Ghost note | velocity 0 with palm | the pluck itself |

These should be exposed as MIDI-mappable controls (memory, MIDI everything mappable). Nothing in the repo is
licensed to ship as a recorded noise table (IDMT licence conflict, measurements doc section 7), so all of this is
synthesised.

---

## 5. Measurement data used here (from the reference doc)

Pick (PK), rise (peak minus onset, 20 ms RMS), per instrument-string group, 12 groups (calc, median about 82 ms):
160.4, 86.6, 81.8, 72.9, 130.0, 91.5, 69.7, 81.7, 155.1, 122.7, 77.8, 63.9.

Fingerstyle (FS), rise: median about 46 ms, range 20 to 252 ms (12 groups).

Slap thumb (ST), rise: median about 10.5 ms (values 9.9 to 116 ms; one group at 116, one at 28).

Fingerstyle partial tilt (pooled): -2.17 [-2.90, -1.58]. Picked: -1.23 [-1.83, -0.81].

---

## 6. Test plan (common)

1. **Estimator.** One attack function for both sides. Recommended: the reference's peak-minus-onset with the 20 ms
   RMS and the 10 to 90 % time with a 5 ms RMS, both reported. Run on the IDMT notes and the bench output.
2. **Brightness.** Partials 8 to 20 relative to 1 to 3, median, per technique. Targets from section 1.
3. **Tilt.** ln A per ln n fit, per technique.
4. **Penetration and energy.** Unit tests for the fret contact (already partly present in `slap.rs`).
5. **Loudness.** Pickup voltage at velocity 0.7 and 0.3 as in the bench's calibration; re-check after each re-map.

---

## 7. Open questions

* **Q1. The 22 ms pick rise.** Where does it come from? The reference doc does not show it.
* **Q2. Polarisation.** Does the bass waveguide run two polarisations? The framework has `displacement_h` in
  `stage.rs`, and it says the resonator may be single-polarisation (the code is there; I did not read the bass
  waveguide). If it is single, the finger's release angle (Chadefaux: 7 to 43 degrees) cannot be modelled, and
  the pickup's pole-axis sensitivity (Guadagnin et al., 2017) cannot shape the tone.
* **Q3. Winding pitch of the set.** Needed for the squeak centre frequency. Source: manufacturer or microscope
  measurement of a roundwound bass string. Not found.
* **Q4. Flesh and fret parameters.** Fingerpad stiffness and damping for a bass player, and the fret height of a
  Precision. Not found in the sources read.
* **Q5. Plucking angle in the data.** Does the IDMT set vary the pluck direction? Probably not, which is why the
  angle cannot be fitted.
* **Q6. Full texts.** Evangelista and Smith (2010), Perng et al. (2010), and the Pavlidou thesis that the
  guitar literature cites (snippet only) should be read in full before a final design.

---

## 8. Prioritised implementation plan

| # | Step | Effort | What improves audibly |
|---|---|---|---|
| P1 | Make the attack estimator the same for IDMT and the bench; resolve the 22 ms figure. | S (a day) | Nothing directly; prevents tuning to a wrong number. |
| P2 | Fingertip: re-map travel to velocity, sweep sticking time 10 to 50 ms and release 0.4 to 3 ms against partials 8 to 20 (target -45.7 dB). | S to M | Largest audible gain: the fingerstyle darkness, about 8 dB. |
| P3 | Pick: sticking 8 to 15 ms at all velocities (travel grows with velocity), mid angle value 0.3 to 0.6 ms, stiffness sweep. | S | Attack shape of the pick; less snap. |
| P4 | Slap and fret: per-string impedance as a library default (not a bench override); per-fret gap. | S | Slap and pop consistency across the neck. |
| P5 | Check fret penetration at 48 kHz against the gap; tune K. | S | Stability; prevents clicks at high velocity. |
| P6 | Noises: squeak as micro-pluck train at `v / p` (S3), fret-crossing burst, finger lift transient, palm clatter. Synthesised, MIDI-mapped. | M | The biggest perceived realism gain for slides and note changes. |
| P7 | Friction element for squeak and fret slide (S1), if P6 is not enough. | M to L | Phase-correct squeak; less of a synthetic buzz. |
| P8 | Second polarisation for pluck and slap, if the waveguide supports it (Q2). | L | Release-angle and pickup-axis effects. |

Order: P1, then P2 and P3 together (they are the same measurement), then P4 and P5, then P6. P7 and P8 are
conditional on the answers to Q2 and Q3.

---

## 9. Sources

* Abesser, J. (2011). IDMT-SMT-Bass v1.1. Fraunhofer IDMT (licence conflict noted in the measurements doc).
* Bilbao, S., Torin, A., Chatziioannou, V. (2014). Numerical modeling of collisions in musical instruments. arXiv:1405.2589. https://arxiv.org/abs/1405.2589
* Bilbao, S., Torin, A. (2014). Numerical simulation of string/barrier collisions: the fretboard. DAFx-14. https://www.dafx14.fau.de/papers/dafx14_stefan_bilbao_numerical_simulation_of_s.pdf
* Chadefaux, D., Le Carrou, J.-L., Wanderley, M., Fabre, B., Daudet, L. (2012). Experimentally based description of harp plucking. https://www.institut-langevin.espci.fr/IMG/pdf/2012_experimentally_based_description_of_harp_plucking.pdf
* Chatziioannou, V., van Walstijn, M. (2015). Energy-conserving contact schemes (arXiv:1501.01493; title unverified). https://arxiv.org/pdf/1501.01493
* Eckerholm, F., Evangelista, G. (2008). The PluckSynth touch string. DAFx-08. https://dafx.de/paper-archive/details/XJTIoSIXj3qqer3WzLlEHQ (abstract only)
* Evangelista, G., Smith, J. O. (2010). Structurally passive scattering element for modelling guitar pluck action. DAFx-10. https://dafx.de/paper-archive/details/gRgxA2XugKVViFx_I_4gOg (abstract only)
* Guadagnin et al. (2017; author list from search snippet, unverified). Analytical modeling and experimental characterization of a magnetic pickup for electric guitar. AES. https://www.aes.org/e-lib/browse.cfm?elib=19201 (author list partial, snippet)
* Issanchou, C., Le Carrou, J.-L., Touzé, C., Fabre, B., Doaré, O. (2018). String/frets contacts in the electric bass sound: simulations and experiments. Applied Acoustics 129, 217-228. (abstract, snippet)
* Issanchou, C., Le Carrou, J.-L., Touzé, C., Fabre, B., Doaré, O. (2017). String / fretboard interaction in electric basses: simulations and experiments. ISMA 2017. https://perso.ensta-paris.fr/~touze/PDF/ISMA_2017_paper_15.pdf (abstract read; redirects to https://perso.ensta.fr/~touze/PDF/ISMA_2017_paper_15.pdf)
* Issanchou, C., Bilbao, S., Le Carrou, J.-L., Touzé, C., Doaré, O. (2017). A modal-based approach for the nonlinear vibration of strings against a unilateral obstacle. Journal of Sound and Vibration 393, 229-251. (title from the ISMA reference list)
* Jindrich, D. L. et al. (2003). Journal of Biomechanics, fingerpad loading rate (snippet; title and page unverified).
* Le Carrou, J.-L. et al. (2013). Harpsichord plectrum-string interaction. SMAC, 155-160. https://www.lam.jussieu.fr/Membres/Castellengo/publications/2013a_Le%20Carrou-SMAC_p.155-160.pdf (snippet)
* Niedt, D. Tech tip: string squeaks. https://douglasniedt.com/Tech_Tip_String_Squeaks.html (practitioner)
* Perez-Carrillo, A. (2019). Finger-string interaction analysis in guitar playing with optical motion capture. Frontiers in Computer Science 1:8. https://frontiersin.org/articles/10.3389/fcomp.2019.00008/full
* Perng, C., Smith, J. O., Rossing, T. (2010). DAFx-10 plectrum paper (title unverified; harpsichord plectrum model). https://www.dafx.de/paper-archive/2010/DAFx10/PerngSmithRossing_DAFx10_P93.pdf (search metadata; full text not read)
* Rank, E., Kubin, G. (1997). A waveguide model for slapbass synthesis. ICASSP 1997. https://www2.spsc.tugraz.at/people/franklyn/ICASSP97/pdf/author/ic970443.pdf (snippet)
* Serafin, S., Avanzini, F., Rocchesso, D. (2003). Bowed string simulation using an elasto-plastic friction model. SMAC 2003. https://air.unimi.it/retrieve/dfa8b99e-e58d-748b-e053-3a05fe0a3a96/serafin_smac03.pdf (snippet)
* Smith, J. O. Physical Audio Signal Processing, ideal plucked string and pick-position comb filter. https://ccrma.stanford.edu/~jos/pasp/Ideal_Plucked_String.html
* Willemsen, S., Bilbao, S., Serafin, S. (2019). Real-time implementation of an elasto-plastic friction model applied to stiff strings using finite difference schemes. DAFx-19. https://vbn.aau.dk/files/310482246/DAFx2019Willemsen.pdf (snippet)
* Woodhouse, J. (2004). Plucked guitar transients: comparison of measurements and synthesis. Acta Acustica 90, 945-965. (metadata; full text not read)

---

## 10. Repository facts used (for the reviewer)

* `crates/lm-modeling/src/excite/pluck.rs`: `PluckParams::fingertip()`, pad constants, `pad_hist` 128 samples.
* `crates/lm-modeling/src/excite/pick.rs`: `PickParams::bass_pick()` (0.8 mm, 0.06 to 0.4 m/s).
* `crates/lm-modeling/src/excite/slap.rs`: `FretParams::default()` (gap 1.2 mm, K 1e7, p 1.5, alpha 0.5, Z 1.5).
* `crates/lm-modeling/src/components.rs`: `StringSet::impedance_at(scale, hz)`.
* `crates/lm-modeling/src/pickup/presets.rs`: `BASS_SCALE_M` 0.8636 m.
* `crates/lm-modeling/src/stage.rs`: two-polarisation resonator interface (`displacement_h`).
* `crates/lm-plugins-modeling/examples/bass_precision_v0.rs`: `voice_params` (per-string impedance), `attack()`
  (10 to 90 %, 5 ms RMS), `THUMB_V`, `PICK_ANGLE` 0.6.
* `crates/lm-modeling-lab/examples/bass_reference.rs`: rise as peak minus onset (20 ms RMS).
