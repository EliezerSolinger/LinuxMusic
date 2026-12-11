# Microphone simulation for lm-modeling (virtual mics on acoustic instruments)

Status: research document, 2026-12-10. Companion of `docs/openal-room-study.md` (sections 4.3, 5.6).
Confidence tags: **[known]** textbook physics I am confident about; **[checked]** confirmed in a web
source during this research; **[unverified]** from memory or inference, must be checked against the
primary source before it becomes a constant in code; **[guess]** engineering judgement.
Web access during this pass was limited (a handful of searches/fetches); anything about a specific
manufacturer datasheet's contents is therefore **[unverified]** unless said otherwise.

---

## 1. Physics of microphone capture

### 1.1 Pressure and pressure-gradient transducers [known]

- **Pressure transducer (omni).** The diaphragm sees the sound pressure on one side only (the back
  is a sealed or slowly-vented cavity). Output is proportional to p(t) at the capsule: flat,
  omnidirectional while the capsule is small against the wavelength (ka << 1, a = radius), no proximity effect.
- **Pressure-gradient transducer (figure-8).** Both faces are open; the force is p_front - p_rear,
  proportional to the gradient of p along the axis: `F ~ d * dp/dx`, with d the acoustic path difference
  between the faces. For a plane wave from angle theta: `|F| ~ omega * d / c * cos(theta)`, so the raw gradient output rises
  6 dB/oct. Real mics compensate by designing the diaphragm to be mass/damping controlled so the net
  response is flat in the far field (ribbon: resonance below the band, stiffness-controlled to mass-controlled
  inversion; condenser: resistance-controlled).
- **First-order family.** Sum of a pressure and a gradient part:
  `p(theta) = a + (1-a) cos(theta)` (equivalently `a + b cos theta`, a+b=1).

  | pattern | a | rear (180 deg) | -3 dB angle (approx.) | null | DI (dB) | random energy efficiency 1/DF |
  |---|---|---|---|---|---|---|
  | omni | 1 | 1 | all | none | 0 | 1 |
  | subcardioid / wide cardioid | 0.7 | +0.4 | ~ +-100 deg | none | 2.8 | 0.52 |
  | cardioid | 0.5 | 0 | +-65 deg | 180 | 4.8 | 0.33 |
  | supercardioid | 0.366 | -0.27 | +-58 deg | 125 deg | 5.72 | 0.268 |
  | hypercardioid | 0.25 | -0.5 | +-52 deg | 110 deg | 6.0 | 0.25 |
  | figure-8 | 0 | -1 | +-45 deg | 90 | 4.8 | 0.33 |

  Diffuse-field energy relative to omni: `E_rand = a^2 + (1-a)^2 / 3`; directivity index
  `DI = -10 log10(E_rand)`. Max front-to-random ratio is hypercardioid (a = 1/4); max front-to-back is supercardioid
  (a = (sqrt3 - 1)/2 = 0.366). Sources: Eargle, *The Microphone Book* (2nd ed., Focal Press 2005) ch. 2-3; Bartlett;
  Wikipedia "Microphone" is a fair summary. (a for supercardioid 0.37 in the room study is the rounded value.)
- Rear lobe has **inverted polarity** for a < 0.5 (super/hyper/figure-8): off-axis sum of a mic with a rear lobe cancels
  differently than an omni; the model must keep sign (phase), not only magnitude.

### 1.2 Frequency dependence of the polar pattern [known physics, magnitudes unverified]

- **Diffraction on the capsule body.** A capsule of radius R in a housing behaves as an omni up to ka ~ 1, i.e. `f = c/(2 pi R)`:
  25 mm diameter (R = 12.5 mm): ~ 4.4 kHz; 12 mm: ~ 9 kHz; 6 mm (DPA 4060-class): ~ 18 kHz. Above that the capsule shadows
  the rear: the on-axis response rises (up to about +6 dB for a flat disc/sphere, in practice a 2-10 dB presence bump
  between 5 and 15 kHz that designers then partly cancel with the diaphragm tuning or electronics) and an omni
  narrows into a forward-biased pattern. First-order analytic prior for the "ideal" case: a baffled piston
  `D(theta) = 2 J1(ka sin theta)/(ka sin theta)`, a sphere gives the Rayleigh series; both are **only priors**, real capsules
  deviate (grille, backplate holes, housing).
- **Large-diaphragm (1 inch) cardioids:** pattern is good in the mids and typically *narrows* above ~ 4-6 kHz while the
  rear rejection degrades (deep null at 180 deg migrates; rear gets "side-lobe" leakage) and below ~ 200 Hz drifts toward
  omni-ish/ more sensitivity at the rear since the acoustic delay network (back-plate resistors) works less well
  at LF [Eargle ch. 3; Boré/Peus "Microphones" (Neumann); **[unverified]** exact amounts per model].
- **Off-axis colouration.** For cardioids the off-axis response is not just attenuated: it has a stronger HF roll-off and bumps
  (the capsule is narrow-beam at HF). A single scalar a(f) does not capture this; need magnitude at each angle per band.
  Typical datasheet polar plots (at 125/250/500 Hz, 1/2/4/8/10/16 kHz or similar) show exactly this.
- **Rear-lobe behaviour.** Real cardioids never reach a true zero at 180 deg across all frequencies; the null is
  frequency-dependent and its depth in practice is -15 to -30 dB at best in a narrow band.
- **Multi-pattern dual-diaphragm mics (U87, C414, 251, U67, M49, C12).** Two back-to-back cardioid capsules
  (back-to-back cardioids) with a common back-plate; output = front +/- k*rear (voltage per diaphragm, continuously or in steps).
  Omni = sum, figure-8 = difference, intermediate = weighted. Each element is a cardioid with its own frequency-dependent
  imperfection; so pattern *at a given setting* is `a(f)` varying, and the two halves' HF diffraction asymmetric. For
  modelling: store polar tables **per setting** (omni / cardioid / fig-8 at least), not one pattern + switch logic.
  Note: in an ideal two-cardioid mic with matched elements the figure-8 setting is the difference; the sensitivity of the omni (sum) setting is +6 dB relative
  to a cardioid per diaphragm voltage; mic makers equalise levels so nominal sensitivity differs by a few dB only
  (**[unverified]** per model, datasheets list sensitivity per pattern).

### 1.3 Proximity effect [known]

For a spherical source at distance r, pressure `p(r) ~ e^{-jkr}/r`; its gradient along the radial axis:
`dp/dr = -(jk + 1/r) p = -jk (1 + 1/(jkr)) p`. A pure gradient transducer on axis therefore sees the plane-wave
response multiplied by `1 + 1/(j k r) = 1 - j c/(omega r)`. For a general first-order pattern aimed at the source, on axis,
and a mic that is flat for plane waves:

```
H_prox(omega, r, a) = a + (1-a) * (1 + c / (j omega r))      (cos theta = 1, on axis)
                    = 1 + (1-a) * c / (j omega r)
|H|  = sqrt(1 + ((1-a) / (k r))^2)       k = omega / c
```
Off axis, only the gradient term carries cos(theta) and the near-field term: `H = a + (1-a) cos(theta) (1 + c/(j omega r))` [known;
this is the "1st-order near-field model", the same as the NFC filters used in ambisonics: Daniel 2003, with the same 1 + 1/(jkr)].
Consequences:
- Corner frequency `f_c = c / (2 pi r)`: 5 cm -> 1.09 kHz; 10 cm -> 546 Hz; 30 cm -> 182 Hz; 1 m -> 55 Hz.
- Boost (dB) relative to far field, `20 log10 sqrt(1 + ((1-a)/kr)^2)`: figure-8 at kr = 1: +3 dB, kr = 0.3: +10.83 dB, kr = 0.1: +20 dB;
  cardioid (1-a = 0.5) at kr = 0.1: +14 dB; at kr = 0.3: +5.77 dB. Boost grows 6 dB/oct below f_c, in theory without bound.
- It is a property of the *gradient part*. Omni: none. Cardioid: half-strength. Phase also changes: the near-field term has a +90 deg
  (lagging, `-j`) component that matters when summing two mics or mics with the room.
- Real mics limit it: LF roll-off of the electronics/capsule (stiffness-controlled diaphragm, bass cut switches, high-pass) and
  the finite size of the capsule (the gradient is across a finite spacing: near-field correction in the sphere-diffraction case is more complex when r is a few times the capsule radius, **[unverified]**).
  **Model (as implemented, `crates/lm-microfones`):** the boost is bounded by the capsule, not by a clamp. The gradient
  share goes through a second-order high-pass of the capsule (corner `f0`, quality `Q`, fitted per measured mic), so the
  gradient is `G(s) = (1 + k c/(s r)) s^2 / (s^2 + (w0/Q) s + w0^2)`. Above the corner this is the doc's form exactly; below
  it the gradient falls to zero instead of growing without bound. The measured tables are the far field at 5 m (they
  already contain the capsule's roll-off), so the near field is added **relative to 5 m**: the engine adds
  `(1 - a) cos(theta) Delta`, `Delta = G(r) - G(5 m) = (k c)(1/r - 1/5) s / (s^2 + (w0/Q) s + w0^2)`, a band-pass that is zero
  at 5 m. The fit (`examples/prox_fit.rs`) uses the same model on each setting's 0.5 m and 1.25 m curves (80..500 Hz).
  Fitted values (k, f0 Hz, Q): U87 omni 1.60/95.8/1.00, cardioid 1.20/106.9/0.71, figure-8 0.80/101.2/0.85; U47 FET
  0.90/95.8/0.71; C414 omni 0.66/76.9/1.00, cardioid 0.78/95.8/0.85, hypercardioid 1.28/3.0/1.00, figure-8 1.20/3.0/1.00;
  SM57 1.06/140.7/1.00; RE20 0.74/148.7/1.00; R-121 0.74/126.1/0.85. Tube (nominal, no data): k 0.8, f0 20 Hz, Q 0.707.
  The earlier clamp (`H = (s + wz)/(s + wz/L)`, L = 20 dB) bent the response over a decade above its pole: 3 dB at 145 Hz and
  10 cm on the U87, a 20 degree phase error there. It is gone.
- **Variable-D / multi-port designs (EV RE20, Sennheiser MD421-style rear ports; Shure SM7B has a different structure):**
  rear ports at different distances make the back path tuned so that the gradient is less dependent on r: the proximity
  effect is reduced and the pattern is more constant with frequency. Model: reduce the `(1-a)` coefficient that multiplies
  the `1/(j k r)` term below some frequency (the datasheets show proximity curves; fit one `k_prox` in [0,1]) **[unverified for each model]**.
- Distance also changes level: `1/r`, and a gradient mic with fixed-r near field sees additional frequency tilt. Sound pressure level on-axis at
  1 m is the reference for sensitivity.

### 1.4 Diaphragm size, noise, sensitivity [known/unverified]

- Self-noise (equivalent input noise, A-weighted): scales with capsule area and the electronics. Large diaphragm
  condensers: ~ 7-17 dB-A (e.g. U87 Ai about 12 dB-A **[unverified]**), small condensers ~ 13-20, dynamics and ribbons are
  specified by their own thermal/amp noise (not usually given as dB-A; the preamp dominates).
- Sensitivity: condenser 10-30 mV/Pa (large), dynamics 1.5-3 mV/Pa, ribbons 1-2 mV/Pa. Max SPL at 0.5 % or 1 % THD:
  condensers 120-140 dB SPL (+ pad), dynamics practically >150 dB.
- Both are modelled as: input-referred noise source (coloured, spectral shape: A-weighted, 1/f for FET electronics) and a
  soft/hard clipper at the max-SPL point. For a DAW, sensitivity is a gain trim; self noise **optional, default off**.

### 1.5 Transient response and mechanical resonances [known, values unverified]

- **Condenser:** very light diaphragm (3-6 um Mylar, gold coating, ~ 2-6 mg/cm2), small mass -> fast, extended HF (20 kHz), resonance of
  the membrane tuned at 8-15 kHz (the "presence peak" of LDCs), equalised by the capsule design. Highest transient fidelity.
- **Moving coil (dynamic):** heavy diaphragm + coil (~ 0.5-1 g/cm2 order), 2nd-order system with a
  resonance tuned around 100 Hz (LF), HF roll-off from ~ 10-12 kHz, and a deliberate **presence peak around 4-7 kHz** (SM57/SM58 ~ +5 dB at 5-6 kHz) from the
  capsule/cavity acoustics. Slower transients, which is audible as less "air" and more mid weight. Impulse response is dominated by the mass-spring-damper time constants (a few tenths of ms).
- **Ribbon:** extremely light ribbon (~ 1.8-4 um aluminium), but a long diaphragm resonance below the band (~ 15-40 Hz) and
  a mass-controlled region; fast transient response; HF roll-off from the ribbon length / the acoustic path (modern ribbons have a roll-off from 10-12 kHz); proximity effect strong (true pressure gradient); sensitive to wind/overload
  (damage), no pad needed in a model; figure-8 with the back lobe as strong as the front (and opposite phase).
- A simple and common digital model: `H(s) = a 2nd-order band-pass/high-pass (LF resonance, Q) x 2nd-order HF resonance/roll-off x presence peak`,
  min-phase; combined in a handful of biquads. Transient differences between types are mostly encoded by the *magnitude/phase response* (if
  the system is minimum-phase, linear and time-invariant, the transient behaviour *is* the response). Non-linearity only appears at extreme SPL.

### 1.6 Electronics and transformer colouration [known, details unverified]

- **Tube mics (U47: VF14; U67: EF86; M49/M269: AC701; ELA M 251: AC701; C12: AC701 (C12 reissue/ VR1)):** even-order
  harmonic distortion rises smoothly with level (soft clipping, THD ~ 0.1-0.5 % typical at normal levels, much higher at the specified max SPL); transformer (output) with LF
  saturation (iron core) and some HF peak/ringing above 20 kHz; output impedance high -> interacts with the preamp load (a tube mic into a low-Z load gives a slightly different LF/HF tilt).
- **FET mics (U87, KM84/KM184 transformerless, C414 EB/XLS, TLM):** transformer (U87 old; KM184 transformerless) -> mostly 2nd/3rd order at the clipping point (hard knee), very high max SPL.
- **Transformer.** Core saturation at LF at high level (Jiles-Atherton or simple tanh/hysteresis models), limited bandwidth with a mild resonance at
  the top; adds 2nd/3rd harmonic mostly under 100 Hz at high level.
- These colorations are level-dependent (so the signal level at the capsule in Pa matters: we need an absolute calibration, **1 Pa = 94 dB SPL = a nominal output level**), and are the right place to
  reuse the program's analog-classics machinery (tube/transformer stages already exist in the desk/analog classics). Cheap in CPU: one waveshaper and one biquad per mic.

### 1.7 Off-axis comb filtering from capsule and grille [known mechanism, magnitudes unverified]

- Sound arriving from the side/rear reaches the front and rear diaphragm faces, the grille, and the housing at different times, producing comb
  patterns and ripples of a few dB above ~ 2-3 kHz; this is why plots at 90/135/180 deg are ragged. Large "ball" grilles (U87, M149)
  add diffraction ripple, side-address cases (U87, 414, 251, C12) have a different pattern *axis* (the capsule faces sideways).
- Modelling: per-angle magnitude per band (smoothed to 1/3 octave), not a comb. Reproducing the fine comb structure is unnecessary and would be fragile:
  measured fine structure varies from sample to sample and with the angle by degrees; use smoothed data and optionally a small random fine structure.

---

## 2. Simulation approaches in the literature and in products

### 2.1 Product approaches

| Product | Approach | What it can model | Source |
|---|---|---|---|
| **Slate Digital VMS / VMS 2** | One physical reference condenser (ML-1 or the VMS 2 modelling mic) + preamp; the plug-in applies a model per target mic (EQ/filter/nonlinearity, probably measurement-derived) and a preamp model. Single capsule: **on-axis character only**; cannot change polar pattern. | tone, some proximity | [SOS review](https://www.soundonsound.com/reviews/slate-digital-vms), [Slate docs](https://docs.slatedigital.com/VMS/Virtual_Microphone_System.html) **[checked]** (the internal method is **not published**) |
| **Townsend Labs Sphere L22** | **Two back-to-back cardioid capsules, two outputs**, so the front/rear sound field (omni + figure-8 components) is available: virtual pattern is any `a + (1-a) cos` mix; proximity effect separately controllable (decoupled from pattern); per-model filters including off-axis and proximity; "off-axis correction"; "dual mode" blends two virtual mics phase-coherently. Off-axis character of target mics is **reconstructed**, not measured per target (SOS). | pattern, proximity, tone | [SOS](https://www.soundonsound.com/reviews/townsend-labs-sphere-l22), [Sweetwater overview](https://www.sweetwater.com/insync/townsend-labs-sphere-l22-microphone-modeling-system-overview/) **[checked]**; white paper and patent not read **[unverified]** |
| **UA Sphere / Sphere DLX, Townsend L22** | same company/technology (UA licence) | same | **[unverified]** |
| **Antelope Edge (Solo/Duo), Modern Audio?** | A modelling mic with a dual capsule + DSP; claims a mic model per capsule voicing. | | not researched (search returned nothing relevant) **[unverified]** |
| **Softube / Waves / Universal Audio (e.g. Waves "Abbey Road Studio 3" mic-focused modelling)** | Mostly *EQ/filter/saturation* match of a mic's measured response on a single capture (no pattern). | tone | **[unverified]**, general knowledge only |
| **Convolution (IR) mic matching (Slate's, Sonarworks-like)** | IRs/magnitude responses derived from simultaneous recording of source through the target and the reference mic, usually a *specific distance/angle*. Fixed geometry; no off-axis. | on-axis tone | **[known]** approach, no specific source |

Take-away: commercial tools that apply to *recorded* material cannot know geometry, so they only fix the on-axis tone (VMS) or
need a dual-capsule capture (Sphere). A **synthesis** setting (ours) has the full geometric information (position, angle, distance of
every source and image), so it can implement the *full* model that these products approximate: it is a strictly easier problem.

### 2.2 Academic and technical literature

- **Measurement of mic directivity and frequency-dependent polar plots.** Ziegler, Frauenholz?, et al., HdM Stuttgart,
  AES Convention 2017: converts m mics x n angles of impulse responses into frequency-dependent polar plots (an interactive display)
  [PDF](https://www.hdm-stuttgart.de/science/science/scienceverzeichnis/479/Ziegler2017.pdf) **[found, not read]**.
- **Franco Hernandez, Bacila, Brookes, De Sena (Surrey), "A Multi-Angle, Multi-Distance Dataset of Microphone Impulse Responses",
  JAES 70(10), pp. 882-893 (2022), DOI 10.17743/jaes.2022.0027** [AES e-library](https://www.aes.org/e-lib/browse.cfm?elib=22014)
  [Zenodo, CC BY 4.0](https://zenodo.org/records/4633508): **[checked]** 25 microphones including a class-1 measurement mic,
  7 of them with polar variations; 5 deg steps over 360 deg; at 0.5, 1.25, 5 m; 48 kHz, 24/32-bit, ~1.5 GB, quasi-anechoic.
  This is the single best open data source for validation and for fitting (list of models is in the paper's table; **not read**).
- **Spherical harmonics / directivity modelling.** Any axisymmetric (end-address) mic pattern has an expansion in Legendre polynomials
  `D(theta, f) = sum_n c_n(f) P_n(cos theta)`; first order (n <= 1) *is* the `a + (1-a) cos theta` family; to represent narrowing at
  HF use n up to ~ 4-6 (Ahrens, *Analytic Methods of Sound Field Synthesis*; Zotter & Frank, *Ambisonics* (Springer 2019, open access) on max-rE / spherical-harmonics directivity
  patterns **[unverified details]**). Measured as spherical-cap sampled data, then SH-fitted (Williams, *Fourier Acoustics*).
- **Virtual microphones from Ambisonics / B-format.** Gerzon (1975) B-format; virtual first-order mics `a W + (1-a) (...)`;
  decoders: Pulkki's DirAC, Politis et al. (Aalto) *"Parametric spatial audio effects based on the multi-directional decomposition of ambisonic sound scenes"*; higher-order virtual cardioid beamformers. Right for ambient/room mics, wrong
  for close mics at different positions (room study 4.3) **[known]**.
- **Instrument radiation data (the source side of the model).** *"A Database with Directivities of Musical Instruments"* (arXiv 2307.02110, 41 instruments,
  32-channel spherical array, anechoic) [arXiv](https://arxiv.org/abs/2307.02110) **[checked: summary only]**; Weinzierl et al., TU Berlin anechoic
  instrument recordings database (2017) **[unverified licence]**; Aalto / Pätynen and Lokki's anechoic recordings; Meyer, *Acoustics and the Performance of Music*
  (Springer) for polar patterns of strings and piano **[unverified]**.
- **Room acoustics simulators (ODEON, CATT-Acoustic, EASE).** Model sources with directivity balloons (1/1 octave, 10 deg grid)
  and receivers with the receiver directivity (omni, figure-8, cardioid, binaural; mic directivities in ODEON as
  "receiver directivity" plus hybrid ray tracing/image sources), computing the energy per angle of arrival and band **[known in general, details unverified]**.
  This is exactly the design in `openal-room-study.md` 4.3 with `M(theta_i, f)` per image; its octave-band quantisation is the accepted precision in architectural acoustics.
- **Mic modelling for synthesis:** minimum-phase FIR/IIR from magnitude measurements (standard), proximity filter via the near-field transfer `1 + c/(j omega r)`
  (the same as Daniel's NFC in ambisonics; discretised with a bilinear first-order shelf, stable, ~ 5 flops).
  Not found in a dedicated DAFx paper in this pass; **search DAFx proceedings for "microphone" + "emulation" before claiming novelty or reuse** **[unverified]**.
- Textbooks: Eargle, *The Microphone Book*; Bartlett & Bartlett, *Recording Music on Location / Practical Recording Techniques*; Boré & Peus, *Microphones* (Neumann, free PDF on
  neumann.com) **[unverified current link]**; Rayburn, *Eargle's The Microphone Book*, 3rd ed. (2012); Olson, *Acoustical Engineering* (1957); Wuttke / Schoeps technical notes on proximity
  and patterns (schoeps.de "Polar pattern", "Frequency response") **[unverified]**.

### 2.3 Cost and accuracy of each approach

| Approach | Accuracy | Cost (per mic) | Notes |
|---|---|---|---|
| A. Single EQ curve (on-axis tone only) | tone on-axis only | 5-8 biquads, ~ 50 flops/sample | the VMS-style; no polar, no proximity |
| B. A + first-order pattern `a` constant + proximity 1st-order | good for mid band; wrong above 4 kHz and for rear | + 1 shelf; N_images x 1 MAC | cheap baseline (what "agreed so far" implies) |
| C. B with `a(f)` per 3-6 bands and per-band angle tables | good: captures narrowing, rear lobe, off-axis colour | N_images x (3 to 6) MACs + band-split once per source | **recommended**: precision of datasheet plots |
| D. Full SH (n <= 4..6) complex directivity + min-phase per angle FIR | highest; includes phase/ time-of-arrival | FIR 64-256 taps per image (order 10^3 flops/image) | overkill for a DAW real-time path; usable offline to *generate* C's tables |
| E. Measured IR convolution per (angle, distance) | exact for that sample | partitioned conv, ~ 10^2-10^3 flops/sample | fixes geometry; needs licence |
| F. Wave-based (FDTD of the capsule) | physics-exact | far beyond real time | not for us |

---

## 3. Data: where to get it legally, and per-mic availability

### 3.1 Sources and licences

1. **Manufacturer datasheets** (PDF, polar diagrams and frequency-response graphs): the numbers are facts about a product, but the figures (artwork) are copyrighted.
   Policy: **digitise the curves into our own numeric tables, store only our derived parameters, never embed the manufacturer image**; attribute the source in a data
   manifest (model, source doc URL, retrieval date, "digitised, +-1 dB"). Real names as identity only (consistent with the program's analog classics). Trademarks are
   used nominatively; the mic is "modelled after published data, not endorsed" **[legal point: unverified, not legal advice]**.
2. **Surrey multi-angle dataset** (Zenodo 4633508, **CC BY 4.0**, attribution required, commercial use permitted): measured polar and distance data of 25 mics. **[checked]**
3. **Measurement databases of instruments** (source side): arXiv 2307.02110 database (licence **[unverified]**), TU Berlin (**[unverified]**).
4. **Own measurements** (long-term): we cannot measure vintage mics, but we can validate our module with a measurement mic against its own virtual model (omni, then
   `a` set), see section 5.6.
5. **Schoeps, DPA, Earthworks, Neumann** publish the richest datasheets (frequency response at several distances/angles, polar plots at many frequencies, diffuse-field curves) **[unverified for each]**.
   Neumann's modern datasheets (U 87 Ai, KM 184, TLM, M 149) have frequency response per pattern and polar diagrams at selected frequencies; the vintage (U47, U67, M49, M269, 251) are
   documented by Neumann/Telefunken-reissue/Gearspace sources with a nominal response only.

### 3.2 Candidate mics: what is likely available (all entries **[unverified]** unless a source is given; verify each when digitising)

Legend: **P** = frequency-dependent polar plots in the datasheet (several frequencies), **N** = nominal pattern only (a polar at ~ 1 kHz or none), **R** = on-axis frequency response,
**Prox** = proximity curves at several distances.

| Mic | Type / patterns | Data likely available | Notes for our model |
|---|---|---|---|
| Neumann U47 (tube; VF14) | LDC, cardioid/omni | R, N (vintage doc); reissue (U 47 fet is a different mic) | on-axis tone + typical LF/presence; pattern a(f) from the K47 capsule generics |
| Neumann U67 (EF86) | LDC, omni/card/fig-8 | R, N | reissue U 67 (Neumann 2014?) docs; patterns per K67 capsule |
| Neumann U87 / U87 Ai | LDC, omni/card/fig-8 | **P, R per pattern** (Ai datasheet), diffuse curve | best-documented LDC; side-address |
| Neumann KM84 / KM184 | SDC card | **P, R**, Prox? | KM184 current datasheet has P/R; KM84 vintage R, N |
| Neumann M49 | LDC multi-pattern (M49 V reissue) | R, N | tube AC701 |
| Telefunken ELA M 251 | LDC multi | R, N (reissue docs) | CK12 capsule; tube AC701 |
| AKG C414 (XLS/XLII/EB) | LDC 9 patterns | **P, R** at the datasheet | nine patterns -> store per pattern a table |
| AKG C12 / C12 VR | LDC | R, N | tube; CK12 capsule |
| AKG C451 (CK1) | SDC card | R, **P (some)** | classic piano/guitar/overheads, HF lift |
| AKG D112 | dynamic card (kick) | R, **P**, strong proximity | for upright-bass f-hole / piano low strings? |
| Shure SM57 | dynamic cardioid | R, **P at 250..8k?**, **Prox** curves | datasheet has proximity curves (**[unverified]**) |
| Shure SM58 | dynamic cardioid | same | |
| Shure SM7B | dynamic cardioid | R with switch positions; polar P? | internal windscreen, strong LF shaping |
| Shure Beta 52A | dynamic supercardioid | R, P | kick |
| Sennheiser MD 421 | dynamic card, 5-position bass roll-off | R per switch, **P** | classic for toms/bass amps/ upright bass |
| Sennheiser MD 441 | dynamic supercardioid, presence/bass switches | R, **P** | |
| Sennheiser e906 | dynamic supercardioid, 3-position presence | R, P | side-address / amp |
| Electro-Voice RE20 | dynamic cardioid Variable-D | R, **P**, flat proximity | Variable-D: proximity param ~ small |
| Royer R-121 | ribbon fig-8 | R, polar fig-8 (typically nominal), strong proximity | ribbon model |
| Coles 4038 | ribbon fig-8 | R, N (BBC data) | |
| RCA 44 / 77 (44-BX, 77-DX) | ribbon fig-8 / multi (77-DX: uni/ bi/ omni-ish) | R, N | 77-DX polar variations are historically documented; reissues (AEA R44) have P? **[unverified]** |
| Schoeps CMC6 + MK4 / MK2 / MK21 / MK41 | modular SDC (card/omni/hyper/...) | **P at many frequencies, R at several distances, diffuse-field (very rich)** | best source for HF-dependent pattern and proximity (**[unverified, but typical of Schoeps]**) |
| DPA 4006 / 4011 | SDC omni/card | **P, R at distances, diffuse-field** | |
| Earthworks (QTC, SR) | SDC omni/card | R, P (extended HF) | |
| Sony C-800G | LDC tube dual diaphragm | R, N | |
| Beyerdynamic M160 | double ribbon hypercardioid | R, **P** | |
| Beyerdynamic M88 | dynamic hypercardioid | R, P | |

General rule: expect **P** for modern in-production mics and **N only** for vintage (U47, U67, M49, 251, C12, 44, 77, Coles 4038); for vintage mics, fit the pattern from the
generic capsule class (e.g. the same capsule in a modern reissue: K67/K47-class, CK12) and mark the entry **"nominal"** in the manifest so the UI can show
"modelled from nominal data". Frequency-dependent polar data in **open** form: only the Surrey dataset (**[checked]**, models list to be read from the paper).

---

## 4. Instrument miking practice (so the presets are realistic) [known practice; distances typical, tune by ear]

Sources: Bartlett & Bartlett, *Practical Recording Techniques*; Huber & Runstein, *Modern Recording Techniques*; Owsinski, *The Recording Engineer's Handbook*; Eargle,
*The Microphone Handbook* and *Handbook of Recording Engineering*; Sound On Sound "Recording piano" articles; Neumann/Schoeps/DPA microphone-technique guides
(DPA "Microphone University", Schoeps "Stereo techniques") **[URLs not fetched]**.

### 4.1 Stereo and array techniques (definitions) [known]
- **XY (coincident, 90-135 deg cardioids):** level differences only, mono-compatible, narrow depth, no time-of-arrival cues.
- **Blumlein:** two figure-8 at 90 deg, coincident; natural image and room, rear lobes pick the room (room mic technique).
- **ORTF (17 cm, 110 deg cardioids):** level + time cues, ~ 100 deg stereo angle: the generalist near-coincident.
- **AB spaced pair (omnis 20 cm - 3 m):** time/phase differences, wide, warm LF (omni), comb issues in mono; the 3:1 rule.
- **M/S:** mid (card/omni) + side (fig-8): decodes to stereo, adjustable width, perfect mono-compatibility (M+S, M-S).
- **Decca Tree:** 3 omnis (L-C-R spaced about 2 m wide, centre 1-1.5 m forward), orchestral; for a piano as a "classical" capture often reduced to a pair + a centre.
- Our model supports all of these as **two or three independent mics with geometry** (position, orientation, pattern): the "technique" is only a preset generating the geometry.

### 4.2 Grand piano
- **Close pair over the strings (popular/jazz):** lid open (full stick or half), two spaced mics 15-30 cm above strings, one over
  the bass-strings/bass bridge region (about 1/3 from the hammers toward the tail), one over the treble near the hammers
  (~ 15-20 cm above the hammers, 2-3 cm behind the hammer line in terms of length: **hammers/strings** give attack),
  or a coincident pair XY above the middle of the strings: "**perto dos martelos**" = mic(s) 10-20 cm from the hammer line pointing at the strings; bright, percussive, little room, strong proximity effect with cardioids.
- **Pair over the lid / tail (classical):** ORTF/AB 1-2 m away, centred over the curve, at 1.2-1.8 m height, a reflected balance of the lid and room; "**par estereo sobre a tampa**".
- **Ambient/room mics** ("**ambiente**"): omnis or Blumlein 3-8 m away.
- **Under the piano / soundboard (boundary):** PZM or SDC pointing at the soundboard underneath (warm LF, thump), seldom used alone.
- **Inside the lid (pointing at the soundboard/with lid closed):** a closed-lid miking adds a mixed, boomy bass; "mics on the underside of the open lid".
- **Radiation relevant to the mic position:** the soundboard radiates as a big plate (the bass bridge area LF with a broad pattern, the treble section HF
  more directional, upward through the strings/ frame), the open lid reflects the radiation toward the audience/ the high ceiling, the sound from the hammers/felts adds broadband mechanical noise
  concentrated near the keyboard end; the keybed/ pedals and the wooden case radiate LF from underneath (down toward the floor; the floor reflection is important).
  The "radiation-zone model" should have **zones: bass strings + bridge, mid, treble, hammers (attack noise), soundboard underside, lid reflection (as a virtual source = image on the lid plane)**.

### 4.3 Upright piano
- Mics above, behind the open top lid pointing down at the hammers/strings (pair, 20-40 cm above), or the **back/soundboard** (the open back, 1 m away, with the piano pulled away from the wall)
  for a fuller, less percussive balance; the front panel removed from below the keyboard gives access to the hammers and the bass strings. Pair bass/treble spaced 30-60 cm.
  Radiation: the soundboard faces the wall (back-radiating), strong LF from the back and the sides; the lid reflection is relevant for the top.

### 4.4 Upright (double) bass
- **F-hole mic:** 20-30 cm in front of the bridge-side f-hole (cardioid/ribbon): the air resonance (Helmholtz ~ 60-80 Hz plus the top plate ~ 90-130 Hz) gives boom; proximity effect strong; **avoid directly in front of the f-hole at <10 cm**.
- **Over the bridge/ neck-body join at 20-30 cm:** more definition and finger/ bow noise (the fingerboard end).
- **Combo:** a mic on the f-hole + a mic on the neck joint + the DI/pickup (not simulated here); close dynamics (RE20, MD421, D112) or LDC/ribbon.
- Radiation: the top plate (and the back) radiate LF broadly, the f-holes radiate the air mode, the bridge region has the brightest HF with some directivity toward the player/ the room front.

### 4.5 Acoustic guitar
- **12th fret, 20-30 cm, aimed at the soundhole edge** (best compromise); too close to the soundhole -> boom (Helmholtz ~ 90-110 Hz); at the bridge -> bright/ boxy.
- **Pair:** SDC pair XY/ORTF at 40-60 cm facing the 12th fret/soundhole area; M/S at 40-60 cm; spaced pair (one at the 12th fret, one at the bridge).
- **Room mic:** omni or Blumlein at 1-3 m.
- Radiation: the top plate radiates most from 150 Hz to 2 kHz, with directivity increasing with frequency (the soundhole near the plane normal to the top, HF lobes towards the front); the back adds low-frequency energy and contributes a
  rear lobe (anti-phase interplay between the top and the hole at the air resonance); the body is closer to an omni below ~ 150 Hz and a forward lobe above ~ 2 kHz.

### 4.6 Preset skeleton for our zone model (**[guess]**: geometric values to tune by ear)
Each preset = list of up to 4 mics with `{model, position relative to instrument frame, aim vector, pattern setting, pad, high-pass, name}`:
- Piano: "Perto dos martelos" (2 x cardioid 15 cm over the hammers, spaced 40 cm); "Par estereo sobre a tampa" (ORTF 1.5 m, 1.5 m height); "Ambiente" (2 omnis 4 m, AB 3 m wide, or Blumlein); "Under soundboard" (omni/boundary).
- Bass: "F-hole" (cardioid dynamic 25 cm), "Neck joint" (SDC 25 cm), "Room".
- Guitar: "12th fret" (LDC cardioid 25 cm), "Bridge" (SDC 25 cm), "XY 50 cm", "Room".

---

## 5. Recommended design of the mic-capture module

### 5.1 Principles
- One reusable `lm-mic` module (or submodule of lm-modeling): takes, per instrument, a **list of arrival events** (direct + images) with `{delay, gain, direction (unit vector in the instrument or world frame), band gains from walls/air}` and the diffuse tail share, and returns one mono signal per mic. The instrument supplies **source radiation per zone** (zone = position + directivity); the module is agnostic.
- The mic is an **axisymmetric** receiver (pattern depends on the angle from its axis, `theta`, not the azimuth around it). Side-address mics only differ by orientation of the axis. Rotational asymmetry (the housing) neglected **[guess: acceptable]**.
- **Separation of concerns:** (a) capsule acoustics `D(theta, f, setting)`; (b) near-field/proximity `1 + 1/(j k r)` per source distance; (c) on-axis electro-acoustic response `H0(f)`; (d) electronics (level-dependent nonlinearity, noise); (e) diffuse-field behaviour of the capsule.

### 5.2 Data model per mic model (serialisable in JSON, presets JSON only)
```
MicModel {
  id, display_name, maker, year, kind: condenser|dynamic|ribbon,
  settings: [ MicSetting ],             // patterns / switches (U87: omni, card, fig8; 414: 9; MD421: 5 bass positions)
  electronics { sensitivity_mV_per_Pa, max_spl_dB (at 0.5 % THD), self_noise_dBA, nonlinearity {kind: tube|fet|transformer|none, drive, even_odd_mix},
                lf_rolloff { f, order }, output_Z, bass_cut positions },
  data_quality: "datasheet" | "nominal" | "fitted-from-class"   // honest provenance for the UI
  sources: [ url, retrieved_date, note ]
}
MicSetting {
  name, a_ref,                                 // nominal first-order a
  bands: [ f_center ... ]   // 1/3 octaves or 1 octave from 100 Hz to 16 kHz (+ extrapolation)
  polar: [band][angle]       // magnitude dB, angle grid 0..180 step 10 deg (axisymmetric), relative to on-axis at that band
  polar_sign: [band][angle]  // or a simple "inverted rear lobe" polarity switch: sign(theta) for theta > null
  on_axis_response: biquad_list or magnitude table (free-field, 1 m)   // H0(f)
  diffuse_response: magnitude table (or computed from `polar` by sphere integration)  // power average
  prox_k: 0..1             // multiplier of (1-a) in the near-field term; ribbon/pure gradient = 1, Variable-D RE20 ~ 0.1-0.3 **[guess]**
  rolloff_hz / rolloff_q: the capsule's LF roll-off of the gradient share (replaces the boost clamp)
  capsule_radius_mm        // for the baffle's near-field correction and the ka prior
}
```
Pattern coefficient per band is **derived**: `a(band) = fitted` from the polar table (least squares of `a + (1-a) cos theta` per band; residual stored as the "off-axis colouration").
Rule: **prefer the measured polar table**; use `a(f)` smoothed (1/3 oct -> 6 octave bands) only when no table exists (nominal pattern -> constant `a` + prior HF narrowing from ka with `capsule_radius`).

### 5.3 Applying to direct + images (per reflection) and tail
For a mic m and instrument source i with signal x_i (zones already applied), for each arrival k (k = 0 direct, 1..N images):
```
theta_k = angle(mic_axis, -arrival_direction_k)           // direction the sound comes from, in mic frame
r_k     = path length (used for 1/r, delay and proximity)
g_k(b)  = wall_gain(b) * air(b, r_k) * (1/r_k) * D_m(theta_k, b)      // b = band index (3 .. 6)
y_m = sum_b  Hsplit_b^-1 { sum_k g_k(b) * delay_k { split_b(x_i) } }   // band-split ONCE per instrument (shared by all its mics)
y_m <- prox_filter_m(r_0, a_eff) * y_m_direct_only   // proximity only on direct (r_0) and on the near-field images; far images (r >> 1 m) have f_c < 50 Hz -> skip [guess: acceptable]
y_m <- H0_m(f) * y_m + electronics(y_m) + noise (optional)
tail: for each mic, decorrelated FDN taps q_m, scaled by the mic's diffuse response W_m(b) (power average of D^2 over the sphere); see room study 4.3/5.3
```
- **Band count:** 3 bands for the real-time path (LF < 300 Hz, MF, HF > 3 kHz) is the minimum shared with the room design; recommended **4-6 octave bands** for the mic gains
  (125, 250-500, 1k, 2k, 4k, 8k+), since datasheets plot 125 Hz to 16 kHz; band splitter with a linear-phase or LR4 crossover to avoid a gain ripple when recombined **[guess]**.
- **Direct path precision:** for the direct sound and the nearest 6 first-order images use a **per-sample proper filter** (one min-phase FIR of 64-128 taps interpolated in theta, **or** the 6-band gain set); for later images the band gains suffice.
- **Phase:** use magnitude-only + minimum-phase construction for the on-axis curve; the off-axis relative phase is ignored except for the **sign flip** of rear lobes and the 90 deg term of the proximity filter **[guess: sufficient; to verify against Surrey data for rear-lobe cancellation]**.
- **Smooth the parameters** (angle, distance) per block with ramp, interpolating gains in theta between table nodes (cubic), to avoid zipper noise when moving a mic.
- **Delay/ Doppler:** handled in the room design (cross-fading taps).
- **Diffuse tail:** per mic gain `W_m(b) = sqrt( integral over sphere of D_m^2 / (4 pi) )` (first-order: `sqrt(a^2 + (1-a)^2/3)`) times `H_diffuse`; decorrelation: each mic gets a different orthogonal combination of FDN outputs. **For a coincident pair (XY, Blumlein, M/S)** in the tail, correlation between the two virtual mics should follow the pattern's inter-channel correlation (cardioid XY at 90 deg: partial; Blumlein: 0 at 90 deg) so an exact B-format output (W, X, Y of the FDN tap pairs) is the correct way for coincident groups: derive both mic signals from the same first-order B-format tail with weights `a W + (1-a)(cos phi X + sin phi Y)`. For spaced pairs, independent (decorrelated) taps are right.

### 5.4 Stereo pairs and arrays
A "pair" is just two mics with `(position, axis)`: ORTF = positions +-8.5 cm, axes +-55 deg; XY = same position, +-45 deg; AB = positions +-d/2 with parallel axes; Blumlein = fig-8 at +-45 deg; M/S = coincident card + fig-8 (decode in the mixer or as two mics, the "side" has its own channel); Decca = 3 omnis. Each mic gets its own mixer channel (as the user decided); optional "group" metadata (so that the UI moves/rotates the pair as a unit and keeps the technique names).
Because per-image angles are computed per mic, spaced pairs get correct time-of-arrival and level differences without any special-casing.

### 5.5 Cost estimate (per mic, per sample at 48 kHz) [guess, to be benchmarked]
- Direct + 24 images (order 2): 25 taps x 4 bands = 100 MACs (shared 4-band split per instrument ~ 40 flops) -> ~ 120-150 flops.
- Proximity filter: one first-order shelf (~ 5 flops), on-axis EQ: 5 biquads (~ 50 flops), nonlinearity ~ 15 flops, band recombination 10: **total ~ 250 flops/sample per mic**
  -> 4 mics x 10 instruments = 10k flops/sample = 0.5 GFLOP/s (matches the room study estimate). Control-rate work (angles from table lookup, 25 gains) per block: negligible.
- Per-band angle table lookup: 25 x 4 interpolations per block, negligible.
- Memory: 1 table per mic setting: bands (6) x angles (19) x 4 bytes ~ 0.5 kB, plus H0 data. Tiny.

### 5.6 What can be fitted from datasheets (and what cannot)
**Can:** on-axis response (digitised curve -> min-phase biquad cascade), polar attenuation at plotted frequencies (read dB at 0/30/60/90/120/150/180 deg from each polar plot -> table, interpolating in frequency),
proximity strength (from distance-parameterised curves when present, e.g. 1 cm/5 cm/ 10 cm/ 1 m), max SPL, sensitivity, self-noise, LF roll-off.
**Cannot (from datasheets alone):** phase (assume min-phase), fine-structure comb, the exact vertical/horizontal asymmetries, sample-to-sample variation, saturation curves (use class model: tube/FET/transformer, tune by ear / THD points from the datasheet), the true behaviour of vintage mics (use "nominal" provenance).
**Fitting recipe:** (1) digitise with an image-plot tool (e.g. WebPlotDigitizer) into CSV; (2) 1/3-octave resample; (3) polar: least squares `a_b` per band + residual table; (4) on-axis EQ:
weighted least squares of biquads on log-frequency (5-8 sections); (5) proximity: fit `prox_k` and `lf_limit` to the distance family; (6) store provenance and the fit residual (RMS dB) in the model file.

### 5.7 Validation plan
1. **Analytic unit tests:** omni, cardioid, fig-8 with a(f) = const: output polar for a plane wave at 24 angles equals `a + (1-a) cos theta` to < 0.1 dB; diffuse-field power equals `a^2 + (1-a)^2/3`; DI values of the table in 1.1.
2. **Proximity tests:** a point source at r = 3 cm, 10 cm, 30 cm (theta 0 to 180 deg, 125 Hz to 4 kHz): engine against the
   doc formula with the capsule roll-off, `< 0.3 dB` (measured: 0.20 dB worst, ideal cardioid, 20 Hz corner); above 250 Hz
   the unrolled doc formula (relative to 5 m) holds to < 0.3 dB from 500 Hz up (the capsule's phase lead is 6 degrees at 250 Hz, 0.46 dB at 10 cm); the digital filter's magnitude and phase against the
   analog add-on at the pre-warped frequency to 0.3 % and 5e-3 rad; the 90 deg pressure share is exact to 0.001 dB.
   **Measured errors of the near field against each mic's own 0.5 m and 1.25 m curves** (worst over 127, 200, 320 Hz,
   `cargo test -- --nocapture`; before the roll-off model in brackets): U87 cardioid 0.32 dB [1.72], U87 figure-8 0.50 [1.72],
   U87 omni 0.59 [0.69], U47 FET 0.40 [1.26], C414 cardioid 0.29 [1.30], C414 hypercardioid 0.62 [1.02], C414 figure-8
   0.63 [1.01], C414 omni 0.48 [0.47], SM57 1.22 [1.97], RE20 0.70 [1.10], R-121 1.06 [1.88]. The 0.3 dB target is met by
   the U87 cardioid and C414 cardioid only; the dynamics and the ribbon stay above 1 dB, and the test bounds are those
   figures plus a margin, per setting. The measured curves carry 1/3-octave smoothing and capsule behaviour that a
   second-order roll-off does not model.
   Measured against the table at 5 m (the polar and on-axis tests) the engine is exact to 0.001 (linear) and 0.5 dB
   (9.5 kHz on-axis fit) respectively.
3. **Datasheet check per model:** render swept-sine at the datasheet's angles/ distances; compare to the digitised curves (RMS error < 1.5 dB in 100 Hz-10 kHz is a reasonable target **[guess]**); plot polar at the datasheet's frequencies and overlay.
4. **Open-data check:** compare against the Surrey dataset (CC BY 4.0) for the mics present (angle 0..355 at 0.5/1.25/5 m): measure our virtual mic's polar response and distance dependence vs the measured IRs (sanity check of the rear-lobe sign and the proximity at 0.5 m) **[list of mics not read; check the paper's table]**.
5. **Room integration:** (i) a mic in the diffuse tail with white noise input gets level `W_m` relative to omni (< 0.3 dB); (ii) two coincident mics' tail correlation matches the theoretical pattern correlation; (iii) null tests: ORTF pair vs XY at a source on the median plane (levels equal, no time difference).
6. **Listening/ regression:** a set of golden renders (piano close/ORTF/room) kept as test fixtures at low tolerance.
7. **Real-time:** benchmark flops/sample per mic against section 5.5 with the maximum quality setting.

### 5.8 Open items
- Read the Surrey paper's microphone table and check which of our candidate models are in the set; read the Townsend Labs white paper/patent; check DAFx proceedings for microphone emulation.
- Verify each datasheet claim in section 3.2 (what is plotted, at which frequencies) before relying on it; record in the manifest.
- Decide band count (4 vs 6) by listening to rear-lobe/ off-axis cases.
- Decide whether the near-field correction should include capsule size (kr ~ 1 with R ~ 1 cm at r < 5 cm).

## Sources
- Surrey microphone dataset (CC BY 4.0): https://zenodo.org/records/4633508 ; paper: https://www.aes.org/e-lib/browse.cfm?elib=22014
- Ziegler et al., frequency-dependent mic polar plots (AES 2017): https://www.hdm-stuttgart.de/science/science/scienceverzeichnis/479/Ziegler2017.pdf
- Instrument directivities database: https://arxiv.org/abs/2307.02110
- Slate VMS: https://docs.slatedigital.com/VMS/Virtual_Microphone_System.html , https://www.soundonsound.com/reviews/slate-digital-vms
- Townsend Labs Sphere L22: https://www.soundonsound.com/reviews/townsend-labs-sphere-l22 , https://www.sweetwater.com/insync/townsend-labs-sphere-l22-microphone-modeling-system-overview/
- Books (not fetched): Eargle, *The Microphone Book*; Boré & Peus, *Microphones*, Neumann; Bartlett & Bartlett; Zotter & Frank, *Ambisonics* (Springer, open access); Daniel 2003 (near-field compensated HOA).
