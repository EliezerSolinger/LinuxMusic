# Baixo LM: Fender Precision Bass reference data

Research date: 2026-12-11. Purpose: the numbers the `Baixo LM` Precision model needs (geometry, pickup, wiring, strings, playing, reference audio). Read first: `docs/lm-modeling-architecture.md` (sections 0-4), `docs/pickup-simulation.md`, `docs/instrument-datasets.md`.

Marking:

- **[src]** read in a source during this research (URL inline). Search-result summaries count as [src] only where the URL is given and the figure appeared in the summary; they are flagged **[summary]** when the page itself could not be fetched.
- **[forum]** forum or retailer text; anecdotal.
- **[calc]** computed here from the cited inputs; formula given.
- **[unverified]** from memory or not confirmed by any source read here. Must be checked before it becomes a frozen constant.

Scope note: the classic split-coil P-bass is the '57-'62 design. Modern American Standard/Professional/Performer data is given where it differs. No vintage '57 specification sheet was found; every '57 figure below is forum-level or absent.

---

## 1. Geometry

| Item | Value | Source / confidence |
|---|---|---|
| Scale length | 34 in = 864 mm (long scale) | [src] Fender Standard Precision Bass and American Performer pages list 34 in (864 mm) [fender.com/electric-basses/precision-bass/standard-precision-bass](https://fender.com/ectric-basses/precision-bass/standard-precision-bass/0266640506.html) (URL as indexed); [src] D'Addario tension brochure lists 34 in for long-scale electric bass [summary, via D'Addario tension-chart search]. High confidence for modern models. Vintage '57 scale: 34 in, **[unverified]** from memory. |
| Frets | 20 | [src] Fender Standard Precision Bass: 20 frets; Vintera 50s: 20 vintage-style frets [fender.com search summary]. Vintage '57 fret count: **[unverified]** (20 is the standard assumption). |
| Nut width | 1.625 in = 41.3 mm (current American Pro II, Standard) | [src] Fender American Professional II listing, nut width 1.625 in (41.3 mm) [fender.com, American Professional II, search summary]. Vintera 50s 1.75 in (44.45 mm), Classic Vibe 50s 1.685 in [src, retailer/Fender summaries]. **The '57 nut width is not verified**; the 1.5 in figure sometimes quoted for the '57 neck was **not** found in any source and is treated as **[unverified]**. |
| Fingerboard radius | 9.5 in (241 mm) on American Pro II (maple board) | [src] retailer listing quoting Fender spec [search summary]. Vintage '57 radius: **[unverified]** (7.25 in is commonly quoted for vintage Fender necks; not checked). |
| String spacing at bridge | **not found in any source read.** Common P-bass bridges use 19 mm (0.75 in) per string **[unverified]** | Needs the Fender bridge spec. Treat as an open item. |
| Bridge type | 4-saddle, one saddle per string; American Pro II: "4-Saddle HiMass Vintage" (string-through or top-load) [src, Fender listing summary]. Vintage '57: top-load, 4 saddles **[unverified]** | Saddle spacing = string spacing at the bridge (see above). |
| Neck wood | Maple (modern models); vintage '57 necks were one-piece maple with maple or rosewood boards **[unverified]** | [src] American Pro II: maple neck, maple or rosewood board options. |
| Body wood | Alder (American Pro II) [src]. Vintage '57: alder body, sunburst; "alder" is the usual P-bass body **[unverified]** for the '57 specifically. Ash is an option on some later/Japanese models **[unverified]**. | |
| Mass | Shipping weight 19.25-19.35 lb for American Pro II rosewood models [src, retailer listings]. Net weight not found. Typical P-bass net weight is around 9-10 lb **[unverified]**. | Shipping weight includes packaging; do not use as net mass. |
| Body/neck join, pickup location (distance from bridge) | see section 2 | |

Source URLs for the geometry rows: [Fender Standard Precision Bass](https://fender.com/ectric-basses/precision-bass/standard-precision-bass/0266640506.html) (indexed URL, page fetched via search only); [Fender American Professional II](https://www.fender.com/ectric-basses/precision-bass/american-professional-ii-precision-bass/0193932706.html) (search summary); [D'Addario tension chart](https://www.daddario.com/globalassets/pdfs/accessories/tension_chart_13934.pdf) (fetch returned 403 on the PDF; figure taken from the search summary of the D'Addario tension page).

---

## 2. Pickup

### 2.1 Layout

- The split-coil P-bass pickup has two half-coils, each with its own pair of pole pieces (two per string), in a single cover. The design replaced a single-coil with staggered pole pieces in 1957 per the Wikipedia P-Bass article [src, search summary, https://wikipedia.com/wiki/Fender_P-Bass]; the Fender history article describes the 1957 revision as the basis of today's P-bass [src, search summary, https://www.fender.com/articles/gear/legendary-lows-the-precision-bass-story].
- **Which string each half reads**: the two halves are under E+A (bass side) and D+G (treble side), each half wound and magnetised opposite to the other for hum cancellation [src] Seymour Duncan blog ("Why do Fender Precision Bass pickups have two offset coils?", https://www.seymourduncan.com/blog/swd/why-do-fender-precision-bass-pickups-have-two-offset-coils, fetch timed out; summary text only): "one coil magnetized South and the other coil magnetized North", and the coils are offset to widen the tonal range. The explicit E+A / D+G split is **[known]** from general knowledge and is consistent with the summary; it was not quoted by a fetched page.
- **Pole pieces**: two per string. Fender's 1962 reissue uses flush-mount pole pieces; the Pure Vintage '60 set uses staggered hand-beveled pole pieces; the Coastline '60 uses non-staggered [src, Fender and Musicians Friend listing summaries]. Pole spread across both covers is about 2.25 in (57 mm) on a P-style StewMac reproduction [src, StewMac summary, https://www.stewmac.com/electronics/pickups/shop-all-our-pickups/bass-pickups/stewmac-pickups-for-p-bass/]; **not** a Fender figure.
- **Which half is nearer the bridge**: not confirmed by any source read. The offset direction is **[unverified]**.
- **Magnet**: Alnico 5 [src, Fender 1962 reissue listing, https://www.fender.com/accessories/pickups/original-precision-bass-pickups/0992046000.html, search summary].

### 2.2 Position along the string

| Quantity | Value | Source / confidence |
|---|---|---|
| Pickup centre, from the 12th fret (toward the bridge) | ~10.6-11.6 in (270-295 mm) | [forum] TalkBass: "28 5/8 inches from the nut to the center of the pickup" = 11 5/8 in from 12th fret; BassBuzz user: 10.625 in (27 cm) from 12th fret; TalkBass: 11 in from 12th fret to the centre of the E-A pole pieces. [forum, consistent] |
| Pickup centre, from the bridge (derived) | ~5.4-6.0 in = **137-152 mm** | [calc] 34 in scale, 12th fret at 17 in from the nut, so a centre at 28-28.6 in from the nut is 5.4-6.0 in from the bridge. Inputs are forum. |
| Split distance (E+A centre to D+G centre) | **not found** | Needs a measured vintage P-bass. Open item. |

Note the pickup centre as a fraction of scale: 137-152 mm / 864 mm = 0.16-0.18 from the bridge end. The framework stores positions as a fraction of scale length (`pickups::PRECISION_SPLIT_COIL` in `docs/lm-modeling-architecture.md` 3.2); the value to use is `0.165 +/- 0.01`, **[forum-based]**.

### 2.3 Pickup height

- Fender's method: pole piece to the bottom of the string, measured on the bass side and the treble side, with the last fret held down [src, Fender support, https://support.fender.com/en-us/knowledgebase/article/KA-01903, search summary].
- Fender's recommended height for a Jazz Bass: about 6/64 in (2.4 mm) on both sides [src, Fender factory-spec and manual excerpt, search summary]. Rule: bass side lower than treble side, because the wound strings have more mass [src, search summary, Fender support].
- Single-coil guitar reference (not bass): 5/64 in bass side, 4/64 in treble side [src, search summary, blog quoting Fender; the blog text has a typo, "5/65"].
- P-bass specific height: **not found**. Use 2.4 mm (bass side 2.0-2.4 mm, treble side 2.4-2.8 mm) as a starting point, **[unverified]** for the P-bass.
- Action reference (string height at the 12th fret): about 2 mm (5/64 in) for most basses, some as low as 1.5 mm [forum/guide summary, https://www.stewmac.com/video-and-ideas/online-resources/learn-about-string-action-and-setup/ultimate-guide-to-bass-setups/ not fetched]. Fender's spec chart measures at the 17th fret, not the 12th [src, Fender factory-spec support page, search summary].

### 2.4 Electrical values

| Quantity | Value | Source / confidence |
|---|---|---|
| DC resistance (split-coil, '62 reissue) | **10.5 kOhm** | [src] Fender Pure Vintage '62 P-bass pickups, DC resistance 10.5K, Alnico 5, enamel wire [summary of fender.com page, https://www.fender.com/accessories/pickups/original-precision-bass-pickups/0992046000.html]. Custom Shop '62 retailer listing: 10.5K also [summary]. |
| Inductance | **5.9 H** (Fender listing) or **6.4 H** (retailer listing of the Original 1962 set, Guitar Center and Musician's Friend) | [src, conflicting]. The two numbers differ; the cause (set vs measurement method) is not stated. Use 5.9 H as the Fender value, mark the 6.4 H as an alternative. |
| Measured values for '57 or '62 originals | **not found** | No independent bench measurement of an original was located. Open item. |
| Self-capacitance | not found | Derive from the resonance (below) if a measured peak is available. |
| Resonant peak, unloaded (C_tot = winding + cable) | [calc] **f = 1/(2 pi sqrt(L C))**: L 5.9 H with C = 300 pF -> 3.8 kHz; 700 pF -> 2.5 kHz; 1 nF -> 2.1 kHz; with L 6.4 H and C 700 pF -> 2.4 kHz | [calc] from the formula in `docs/pickup-simulation.md` 1.5. C_tot is not measured; the value is the framework's knob. |
| Q at resonance | not found | Use the framework's own R-loading model; do not invent a number. |
| Cable capacitance | **not verified**. The earlier doc used ~100 pF/m; instrument cables are often quoted in pF per foot and the range across cables is wide **[unverified]** | Measure with a cable and an LCR meter; do not use 100 pF/m as fact. |
| Typical pickup heights and resonance with a short cable | Not measured here | |

Note on the earlier figure in `docs/pickup-simulation.md` 1.6 (R 10.5 kOhm, L 5.9 H, Alnico 5, "Fender product page"): confirmed here as the Fender listing value, with the 6.4 H conflict added.

---

## 3. Wiring

| Item | Value | Source / confidence |
|---|---|---|
| Volume pot | 250 kOhm audio (log), two-pot wiring | [src] aftermarket kit listings with "250k CTS pots" [StewMac, Thomann, Reverb summaries]. Fender's original value: **[unverified]** but 250k is the common P-bass value. |
| Tone pot | 250 kOhm audio (log), a passive RC tone (one cap) | [src] same kits: "2x CTS 250 kOhm potentiometers" [Thomann summary]. |
| Tone capacitor | **0.047 uF or 0.1 uF** | [src] Fender's 2013 American Vintage '58 wiring sheet lists **.1 uF, 150 VDC** and a "REV B" drawing that differs from "REV A" [summary of a Fender reissue wiring sheet, reached via search]. Aftermarket kits: 0.047 uF Orange Drop (StewMac, Thomann). The period-correct value for '57-'62 originals is **not verified**; mark as an open item. A 0.068 uF cap gives a darker, more traditional sweep [forum, summary]. |
| Tone circuit | Passive RC: the cap is switched in series with the tone pot's wiper to ground (standard single-cap tone) | [known] general knowledge; [src] consistent with kit wiring summaries. |
| Output jack | 1/4 in, mono; the hum-cancelling split coil is wired in series so the halves add for the string and cancel external hum | [known] + Seymour Duncan summary above. |
| Treble bleed on volume pot | optional, in some vintage-style harnesses [forum/summary] | Not original to all models; **[unverified]** for '57. |

Wiring schematic: the earlier sources read did not include a '57 original factory schematic. Fender's REV B sheet is the best published reference **[summary]**. Treat as a starting point and check against a photo of an original cavity if one is available.

---

## 4. Strings

### 4.1 Sets

- **Regular light, 45-65-85-105, nickel roundwound, long scale**: D'Addario EXL165 (listed gauges .045, .065, .085, .105, a hybrid of EXL170 high strings and EXL160 low strings) [src, Long McQuade and Thomann listing summaries].
- **50-70-85-105 flatwound**: not searched. Common flatwound sets come in this gauge **[unverified]**; check a manufacturer chart before use.
- **50-105 nickel roundwound (EXL160)**: [src] D'Addario product page; per-string tensions at pitch are published for this set (see 4.3).

### 4.2 Construction

- Nickel-wound roundwound: steel core, wrapped with nickel-plated steel round wire; flatwounds: same core with flat-ribbon wrap [known]. Core and wrap materials per set were **not verified** for EXL165. Fender's Bass Strings 101 article was not read.

### 4.3 Tension at pitch, unit mass, and inharmonicity

**Tension at pitch (source data)**
- D'Addario EXL160 (50-105) per-string tensions, long scale 34 in [src, D'Addario product page summary]: G2 .050 = 50.3 lb; E1 .105 = 38.1 lb. The other strings of this set and of the 45-105 EXL165 were **not** retrieved.

**Unit mass (derived)**
- [calc] Using the D'Addario relation T = mu (2 L f)^2 with T in lbf, mu in lb/in, L in in, f in Hz, and g = 386.4 in/s^2 (equivalently T = mu (2Lf)^2 / 386.4 in lbf units):
  - E1 (f = 41.2 Hz, L = 34 in, T = 38.1 lbf): mu = 38.1 * 386.4 / (2 * 34 * 41.2)^2 = 1.876e-3 lb/in = **33.5 g/m**.
  - For the 45-105 set the E1 unit mass is the same string (.105 nickel) only if the wrap is the same; the EXL165 low string is an EXL160 string, so the 33.5 g/m figure applies to the .105 of both sets **[calc, assumes same .105 product]**.
  - Formula source: an online calculator gives the same relation (T = UW (2 L F)^2 / 386.4) [src, search summary of an online calculator page]. A forum worked example gave an implausibly low unit weight for .105 (14.2 lb); it was not used [forum].

**Open-string frequencies (standard, equal temperament, A4 = 440)** [src, search summary of bass tuning references]: E1 41.20 Hz, A1 55.00 Hz, D2 73.42 Hz, G2 98.00 Hz. B0 = 30.87 Hz for 5-string.

**Inharmonicity coefficient B**
- Formula (Fletcher relation, pinned ends): f_n = n f_0 sqrt(1 + B n^2), with, for a homogeneous stiff rod of diameter d, Young's modulus E, tension T, length L:

  **B = pi^3 E d^4 / (64 T L^2)**

  [src] CCRMA, Julius O. Smith, "Modeling stiffness in strings" (https://ccrma.stanford.edu/%7ejos/stiffbowed/Modeling_stiffness_string.html), gives B = pi^3 E d^4 / (64 l^2 T) (summary; page fetched via search only). Penn State page (https://www.acs.psu.edu/drussell/Demos/Stiffness-Inharmonicity/Stiffness-B.html) gives B = pi^2 Y S kappa^2 / (T L^2), which reduces to the same expression for a circular section (S = pi d^2/4, kappa = d/4) [calc]. Clamped ends add a correction (Russell) [src, summary].

- Constants: E for steel ~200 GPa **[unverified]**, not sourced here; steel density 7.9 g/cm^3 **[unverified]**.

- **Coefficient for the E1 string at 34 in** (T = 169.5 N from 38.1 lbf):
  [calc] K = pi^3 E / (64 T L^2) = 31.006 * 200e9 / (64 * 169.5 * 0.864^2) = 7.66e8 m^-4, so **B = 7.66e8 * d^4**:

  | core diameter d | B |
  |---|---|
  | 0.5 mm | 4.8e-5 |
  | 0.8 mm | 3.1e-4 |
  | 1.0 mm | 7.7e-4 |
  | 1.27 mm (0.050 in) | 2.0e-3 |

  These are **upper-bound-style estimates from a solid rod of the core diameter** [calc]. A wound string's bending stiffness is not that of a solid rod of the outer diameter, and the wrap changes the mass but not the stiffness; the real B for a wound bass string must be **measured** (the lab's partial tracker). The framework's test range (`docs/lm-modeling-architecture.md` 4.3: B from 1e-5 to 1e-3) is a plausible bracket. Core diameter of a .105 wound string: **not verified**.

### 4.4 Decay, new vs old strings

- Fresh strings: more upper harmonics; the decline with age is attributed to dirt, corrosion and stretching [src, Premier Guitar "Bass Bench: the mystery of aging strings", https://www.premierguitar.com/bass-bench-the-mystery-of-aging-strings, search summary]. The same column says the loss can be fast, within hours of playing, which the author finds too fast for corrosion alone; the explanation there is speculative.
- A University of Illinois student physics report (Tom Rocko, Spring 2014 project) measured harmonic amplitudes before and after restringing on one Squier and one acoustic bass and found the upper harmonics rise sharply with new strings [src, summary; tiny sample, anecdotal]. URL: https://courses.physics.illinois.edu/phys406/sp2017/Student_Projects/Spring14/Tom_Rocko_Physics_406_Final_Report_Sp14.pdf (not fetched).
- "Dead" strings: forum opinion that a dead spot removes the fundamental more than the harmonics [forum]; not measured.
- Model consequence: the `strings` control's `AgeCurve` (HF T60 and high-partial damping) is consistent with these sources; quantitative values are **not available** and must be measured with a plucked-string recording or FDTD damping (lab).

### 4.5 Flatwound vs roundwound spectrum

- Roundwound: more upper harmonics, because the round wrap is a rougher surface and a rougher excitation/contact [src, Sweetwater, https://www.sweetwater.com/insync/flatwound-vs-roundwound-bass-strings/, summary: "the round wrap ... create more harmonic overtones"].
- Flatwound: warmer, mellower, lower upper-harmonic content, smoother feel [src, Guitar World, https://www.guitarworld.com/features/flatwound-vs-roundwound-bass-strings, summary; Fender summary].
- Decay: an anecdotal forum report says flats decay faster with less sustain [forum]. **Not measured**.
- No controlled spectral or decay comparison (flat vs round, same gauge, same pickup) was found. Measurement would be needed for any constant; the framework's flatwound/roundwound difference should be a damping and harmonic-weight preset, not a sourced number.

---

## 5. Playing

- **Fingerstyle** (index and middle, or thumb in the Precision style): the default; contact point between pickup and bridge. [src, Sweetwater, https://www.sweetwater.com/insync/bass-guitar-techniques-explained-fingerstyle-pick-slap/, search summary]: resting the thumb on the pickup or a thumb rest is a "home position"; forum disagreement on whether this limits tone.
- **Plucking position**: Yamaha Hub guide says the bridge gives a focused tone, the neck a fuller tone, and the fingerboard the "tubbiest" [src, https://hub.yamaha.com/?p=57420, summary]. Premier Guitar "On Bass": playing near the bridge with the bridge pickup at full volume gives a punchy midrange [src, search summary]. No mm figure from a Fender source. Plucking distance from the bridge: **[unverified]**; use the playing position as a parameter (contact position as a fraction of the string length, a range of about 0.05-0.2 from the bridge end, to be validated against the IDMT notes).
- **Palm mute**: the heel/outer edge of the picking hand rests on the strings about 1 in from the bridge; one finger per string [src, Premier Guitar "Palm Mute Like Pino", https://www.premierguitar.com/palm-mute-like-pino, search summary]. Vintage P-basses: a foam/cloth mute on the bridge area is common in photos **[unverified]**; the framework's `damp()` is a per-note value, so palm mute maps to `Articulation::PalmMute` with a damping amount.
- **Pick**: a pick excites the string at a sharper contact; **not researched further**.
- **Slap/pop**: IDMT labels slap-thumb and slap-pluck as techniques (section 6); these are the reference for `Articulation::Slap` and `Pop`.
- **Fret buzz / string-fret contact**: **not researched** in this pass. The Fret-buzz search was not run; the framework's string-fret collision model (`docs/lm-modeling-architecture.md` 4.7) is the place for it.
- **Mute with lift**: lifting the hand after plucking keeps a thumpy attack with sustain [forum, Notreble, summary].

---

## 6. Reference recordings

### 6.1 IDMT-SMT-Bass (Fraunhofer IDMT) [src, https://idmt.fraunhofer.de/en/publications/datasets/bass.html, fetched; Zenodo https://zenodo.org/records/7188892 per search summary]

- **Instruments**: three four-string electric basses, each recorded with **three pickup settings** (9 settings total). Models and pickup types are **not named** on the page. The P-class instrument is **not stated**.
- **Recording**: direct vs microphone is **not stated** on the page. Treat as DI-like **[unverified]**.
- **Techniques (10)**: plucking styles fingerstyle (FS), picked (PK), muted (MU), slap-thumb (ST), slap-pluck (SP); expression styles normal (NO), vibrato (VI), bending (BE), harmonics (HA), dead note (DN). Sub-classes (fast/slow vibrato, semitone/quarter-note bends, slides) are defined in a 2011 AES paper, and the slides were on a fretless bass [src].
- **Range**: E1 (41.2 Hz) to G3 (196.0 Hz) [src].
- **Size**: about 4300 WAV files, 44.1 kHz, 24-bit, single notes, about 3.6 h, 1.58 GB [src, Zenodo summary; repo doc `docs/instrument-datasets.md` 1.1].
- **Licence**: CC BY-NC-ND 4.0, "for evaluation purpose" [src]. **Not shippable**; fitting and comparison only, as already decided in `docs/instrument-datasets.md`.
- **Paper**: J. Abeßer, H. Lukashevich, G. Schuller, "Feature-based extraction of plucking and expression styles of the electric bass guitar", ICASSP 2010 (classification accuracy 93.25% plucking, 95.61% expression, 4300 notes) [src, Fraunhofer publica summary]. Second paper: J. Abeßer, C. Dittmar, G. Schuller, "Automatic recognition and parametrization of frequency modulation techniques in bass-guitar recordings", AES 42nd Conference on Semantic Audio, 2011 [src, page].

**Fit for Baixo LM**: class match only (electric 4-string, several pickup settings, finger/pick/slap). It can fit T60 per partial and attack shapes for finger and slap; it cannot fix the P-bass pickup geometry since the models are not named. The pickup-setting variation may help check the magnetic model's transfer, if the setting labels are studied (not stated on the page).

### 6.2 Other open datasets with P-bass or electric bass

- IDMT-SMT-Bass-Single-Track (17 bass lines, onset/string/fret annotations, CC BY-NC-ND 4.0) [src, Zenodo, from `docs/instrument-datasets.md`].
- Karoryfer Swagbass, Growlybass, Fashionbass, Pastabass (CC0) and Black and Blue Basses (CC0): real models **not confirmed** [src, sfzinstruments list, from `docs/instrument-datasets.md`]. None confirmed as a P-bass. Check the readme in each download before use.
- No open P-bass dataset with split-coil identification was found in this research.

---

## Constants for the model

Confidence: H = high (manufacturer or two agreeing sources), M = medium (one source, forum-consistent, or calc from a sourced input), L = low (memory, unverified), X = open (no value; measure).

| Constant | Value | Unit | Source | Confidence |
|---|---|---|---|---|
| Scale length | 864 | mm | Fender Standard/American Performer pages (34 in) | H |
| Frets | 20 | count | Fender Standard, Vintera 50s | H (modern), L ('57) |
| Nut width (modern) | 41.3 | mm | Fender American Pro II (1.625 in) | H (modern), X ('57) |
| Fingerboard radius (modern) | 241 | mm | retailer quoting Fender (9.5 in) | M |
| String spacing at bridge | 19 | mm | memory | L |
| Pickup centre from bridge | 137-152 | mm | forum (TalkBass, BassBuzz), calc | M |
| Pickup split distance (E+A to D+G) | X | mm | not found | X |
| Pole pieces per string | 2 | count | Fender/StewMac summaries | H |
| Pole spread across covers (P-style reproduction) | 57 | mm | StewMac (not Fender) | M |
| Magnet | Alnico 5 | type | Fender 1962 listing | H |
| Coil DC resistance (split-coil, '62 reissue) | 10.5 | kOhm | Fender listing | H |
| Inductance (Fender listing) | 5.9 | H | Fender listing | H |
| Inductance (retailer, Original 1962) | 6.4 | H | Guitar Center / Musician's Friend | M (conflict) |
| Coil self-capacitance | X | pF | not found; derive from measured peak | X |
| Cable capacitance | X | pF/m | not verified; the old 100 pF/m is not confirmed | X |
| Resonant peak (L 5.9 H, C_tot 700 pF) | 2.5 | kHz | calc | M (depends on C_tot) |
| Pickup height, bass side (Fender JB reference) | 2.4 | mm | Fender JB factory spec (6/64 in) | M (P-bass: L) |
| Pickup height, treble side | 2.4-2.8 | mm | Fender guidance (bass side lower) | L |
| Volume pot | 250 | kOhm, audio | aftermarket kits (CTS) | M |
| Tone pot | 250 | kOhm, audio | aftermarket kits | M |
| Tone cap | 0.047 or 0.1 | uF | Fender REV B sheet (0.1, via summary); kits (0.047) | M (period value X) |
| Scale-length string tension E1 (.105, 34 in) | 169.5 | N (38.1 lbf) | D'Addario EXL160 (50-105 set) page | M |
| Unit mass E1 (.105) | 33.5 | g/m | calc from the tension above | M |
| Open-string frequencies E1, A1, D2, G2 | 41.20, 55.00, 73.42, 98.00 | Hz | standard tuning | H |
| Inharmonicity formula | B = pi^3 E d^4 / (64 T L^2) | - | CCRMA (Smith) | H (formula) |
| Steel Young's modulus | 200 | GPa | memory | L |
| Steel density | 7.9 | g/cm^3 | memory | L |
| B for E1 at d = 1.0 mm (solid-rod estimate) | 7.7e-4 | - | calc | L (not a wound-string value) |
| Measured B, wound bass strings | X | - | measure (lab partial tracker) | X |
| Core diameter, .105 wound | X | mm | not verified | X |
| Flatwound vs roundwound spectrum | X | - | Sweetwater/Guitar World qualitative only | X (quantitative) |
| Plucking position from bridge | X (0.05-0.2 of string length as range) | fraction | forum/Yamaha qualitative | L |
| Palm mute contact | ~25 | mm from bridge | Premier Guitar ("about an inch") | L |
| Fret buzz / string-fret contact | X | - | not researched | X |
| IDMT-SMT-Bass: notes, techniques, range | ~4300; 10 techniques; E1-G3 | - | Fraunhofer page | H (dataset), CC BY-NC-ND (fit only) |

---

## Gaps (not verified)

1. '57 specification sheet: scale-to-nut, nut width, bridge spacing, pole spacing, split distance, and which half sits nearer the bridge. Needs a Fender Custom Shop or a measured vintage instrument.
2. Pickup bench data: DC resistance and inductance of an original (not the reissue), self-capacitance, Q, and the cable capacitance per metre.
3. Original tone capacitor value for each year (0.047 vs 0.1 uF).
4. String: EXL165 core and wrap construction; per-string tensions for the 45-105 set; flatwound 50-70-85-105 chart; core diameter; measured B.
5. Spectrum and decay comparison, flat vs round, new vs old: no controlled source found.
6. Fret buzz and string-fret contact: not searched.
7. Whether the IDMT pickups include a P-class instrument: not stated.
8. Fetches that failed: the Seymour Duncan blog (timeout), the D'Addario tension PDF (403). Their content is from search summaries only.
