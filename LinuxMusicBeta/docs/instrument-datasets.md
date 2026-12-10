# Datasets and reference audio for fitting lm-modeling instruments

Research date: 2026-12-10. Licences were read from each dataset's own Zenodo/web page where marked **[verified]**. Items marked **[unverified]** came from secondary pages or memory and must be re-checked before any use beyond private comparison.

Rules used throughout:

- **Fit** = used offline to fit parameters (T60 per partial, inharmonicity B, pickup/transducer response, attack envelopes). Fitted numbers are facts about the sound and are not a copy of the recording; the licence only matters for shipping the audio itself.
- **Ship excerpts** = may we bundle short attack transients in the program. Only CC0, CC-BY (with attribution file) or CC-BY-SA (share-alike obligations, avoid) qualify. Anything **NC** or **ND** is research and comparison only.
- Storage target: `/Users/castrot1/Desktop/LinuxMusic/refs/datasets/<name>/` (git-excluded). Budget: at most ~8 GB total (disk had ~16-17 GB free).

## 1. Datasets per family

### 1.1 Electric bass

| Dataset | Content | Size | Licence | Ship excerpts? | Fitness |
|---|---|---|---|---|---|
| **IDMT-SMT-Bass** (Fraunhofer IDMT) https://zenodo.org/records/7188892 | ~4300 isolated single-note WAVs, 44.1 kHz 24-bit mono, ~3.6 h. 3 different 4-string electric basses x 3 pickup settings each; E1-G3; 5 plucking styles (finger, pick, muted, slap-thumb, slap-pluck) and 5 expression styles (normal, vibrato, bending, harmonics, dead note; slides on a fretless). Bass models and pickups NOT named. Direct (DI) feel, no mic stated. | 1.58 GB (1,578,223,003 B) | CC BY-NC-ND 4.0 [verified, Zenodo API + Fraunhofer page: "provided for evaluation purpose"] | NO (NC and ND). Research/fit only. | Best. Clean isolated notes with full decay: T60, inharmonicity, attack shape, slap vs finger, 9 pickup/instrument transfer variants. |
| IDMT-SMT-Bass-Single-Track https://zenodo.org/records/7544099 | 17 bass lines with onset/string/fret/plucking-style annotation | 20 MB | CC BY-NC-ND 4.0 [verified] | NO | Low. Phrases, but string/fret labels give per-string checks. |
| Karoryfer Swagbass, Growlybass, Fashionbass, Pastabass (SFZ + WAV multisamples) https://sfzinstruments.github.io/basses | Sampled bass guitars (models not stated in the list) | 138-302 MB each | CC0-1.0 [verified on sfzinstruments list] | YES (CC0) | Medium: multi-velocity isolated notes, CC0 so can also supply shippable attack transients. Which real bass each is: not confirmed. |
| Karoryfer Black And Blue Basses | bass guitars | 961 MB | CC0-1.0 [verified list] | YES | Medium. |
| Rickenbacker 4001 (Project 16) | Rickenbacker 4001 | 508 MB | CC-BY-NC-SA-3.0 [verified list] | NO | Class-specific (Rick, not our named basses). |
| Karoryfer Ergo EUB | electric upright bass, piezo | n/a | CC0 per sfzinstruments "misc" list [verified list] | YES | Piezo upright; not acoustic upright. |
| NSynth bass family (see 1.5) | | | | | |

### 1.2 Upright / acoustic bass

| Dataset | Content | Size | Licence | Ship excerpts? | Fitness |
|---|---|---|---|---|---|
| **U. Iowa MIS double bass** https://theremin.music.uiowa.edu/MISdoublebass.html | Wurlitzer upright double bass (Alison Mann, 2001), anechoic chamber, Neumann KM 84 at 5 ft, DAT; arco and pizzicato, pp/mf/ff, per string; AIFF 16-bit 44.1 kHz mono, 0.8-5.8 MB per file | roughly 100-200 MB for the bass pages [estimate] | No formal licence on the page; described as "freely available", "use without restriction" [verified wording on page; unverified legal status] | Risky: no explicit licence. Use for fit/compare only. | Very good for pizzicato T60/attack, anechoic so body+string without room. Pizz at three dynamics. |
| **Karoryfer Meatbass** (1958 Otto Rubner double bass) https://www.kvraudio.com/news/karoryfer-releases-free-meatbass---double-bass-sample-library-29343 | 434 24-bit WAV, 7 SFZ patches | 189 MB | "free, open source", exact licence NOT confirmed (Karoryfer's others are CC0) [unverified] | Only after reading its licence file | Good candidate, check licence in the zip. |
| TinySOL https://zenodo.org/records/3685367 | 2913 ordinario notes, 14 instruments (contrabass included per SOL family; instrument list not re-checked) mono 44.1 kHz 16-bit | 1.03 GB | CC BY 4.0 [verified] | YES with attribution | Good for arco; "ordinario" only means pizzicato may be absent. Contrabass presence [unverified]. |
| OrchideaSOL | extended techniques incl. pizzicato | n/a | Ircam Forum licence, registration required [verified via search] | NO | Skip unless registering. |
| Philharmonia sound samples https://philharmonia.co.uk/audio-sound-samples/ | double bass notes, several dynamics, arco/pizz | ~several hundred MB (not checked) | "free to use"; GitHub mirror claims CC BY-SA 3.0; terms conflict [unverified] | NO until clarified | Medium (MP3). |

### 1.3 Guitar (electric and acoustic)

| Dataset | Content | Size | Licence | Ship excerpts? | Fitness |
|---|---|---|---|---|---|
| **EGFxSet** https://zenodo.org/records/7044411 | Stratocaster, every note on 22 frets, 5 pickup configurations, clean + 12 hardware effects (each effect a ~430-490 MB zip). The `Clean.zip` is the useful one. | Clean.zip 431 MB | CC BY 4.0 [verified API] | YES (attribution) | Excellent for Strat: all pickup positions, isolated notes, DI. |
| **Guitar-TECHS** https://zenodo.org/records/14963133 | electric guitar, DI + amp mic, per-string MIDI (Fishman Triple Play); single notes, chords, scales, techniques, music | `P1_singlenotes.zip` 109 MB, `P2_singlenotes.zip` 116 MB; the whole set ~4.1 GB | CC BY 4.0 [verified] | YES | Good: single-note DI. Guitar models not checked [unverified]. |
| IDMT-SMT-Guitar https://zenodo.org/records/7544110 | 7 guitars (electric and acoustic), pickup settings varied, DI (one condenser mic), 44.1 kHz; subset1 ~4700 note events 24-bit with techniques | 1.33 GB | CC BY-NC-ND 4.0 [verified] | NO | Very good for fit (same lab, same methodology as the bass). |
| GuitarSet https://zenodo.org/records/3371780 | acoustic guitar, hexaphonic pickup + mic, 360 excerpts ~3 h, performances | mono mic zip 657 MB, hex 3.2-3.6 GB | CC BY 4.0 [verified] | YES | Performances; hexaphonic per-string gives clean per-string decays. Steel-string acoustic (Martin/Gibson class). |
| EGDB (DI electric guitar, 118 min, amp-rendered copies) https://zenodo.org/records/12674910 (EGDB-PG) | | EGDB-PG 1.0 GB | licence NOT found [unverified] | no | Performances; low. |
| GOAT https://arxiv.org/html/2509.22655v1 | paired guitar audio and tablature | ? | not checked [unverified] | ? | Skip for now. |

### 1.4 Piano and keyboards

| Dataset | Content | Size | Licence | Ship excerpts? | Fitness |
|---|---|---|---|---|---|
| **Salamander Grand Piano** (Alexander Holm) https://sfzinstruments.github.io/pianos/salamander | Yamaha C5, 16 velocity layers, 48 kHz 24-bit, 2 AKG C414 AB ~12 cm above strings | 394+ MB (SFZ) | CC-BY 3.0 [verified via sfzinstruments] | YES with attribution | Best open grand: isolated notes, pedal-up decays. Not C7. |
| Accurate-Salamander (remaster) | same samples, tuned/cleaned | 1.6 GB | CC-BY | YES | Same source. |
| MAPS https://adasp.telecom-paris.fr/resources/2010-07-08-maps-database | isolated notes, chords, pieces; Yamaha Disklavier (real) + software pianos (Pianoteq/others, names not confirmed); mic/close | 31-40 GB | CC BY-NC-SA 2.0 FR [verified on ADASP page] | NO | Too big for budget; only the isolated-note Disklavier subset would matter (not downloadable separately [unverified]). |
| MAESTRO v3 https://magenta.tensorflow.org/datasets/maestro | ~200 h performances on Yamaha Disklavier (concert grand class) | ~100+ GB | CC BY-NC-SA 4.0 [verified] | NO | Performances; skip. |
| SMD (Saarland) | Disklavier/Bösendorfer recordings, performances | ? | licence NOT confirmed [unverified] | no | Skip. |
| Headroom Piano | Yamaha C3 | 156 MB | CC-BY-4.0 [verified list] | YES | Small grand, can serve Yamaha class. |
| Splendid Grand Piano (AKAI) | Steinway, model unstated | 77 MB | "Public Domain" [list; unverified] | maybe | Low. |
| VCSL Keys / VCSL | pianos and harpsichords (models not stated); VCSL repo also has misc keys | 680 MB | CC0-1.0 [verified] | YES | Medium. |
| LivingRoom Upright (KeyPleezer) | upright piano | 107 MB | CC-BY-SA-4.0 | avoid (SA) | Yamaha U3 class only. |
| U. Iowa MIS piano https://theremin.music.uiowa.edu/MISpiano.html | Steinway B (not re-checked) anechoic, 3 dynamics | ~ | no formal licence | no | Good for T60. |
| Church Steinway (Pianobook) | Steinway D | 104 MB | licence not listed | no | Check Pianobook terms. |
| UprightPianoKW | upright | ? | NOT FOUND in search [unverified] | | |

### 1.5 Electric pianos and other keys

| Dataset | Content | Size | Licence | Ship excerpts? | Fitness |
|---|---|---|---|---|---|
| **jRhodes3d / jRhodes3c** (Jeff Learman) https://sfzinstruments.github.io/pianos/jrhodes3d | 1977 Rhodes Mark I Stage 73 (our "Rhodes Mark I") | 92 MB unlooped / 18 MB looped | jRhodes3d: samples CC-BY-NC-4.0, other content CC0. jRhodes3c: CC-BY-NC-SA-4.0 [verified list; one KVR/GitHub page said CC0, conflicts] | NO (NC) | Direct model match; use for fit and compare only. |
| Greg Sullivan E-Pianos https://sfzinstruments.github.io/pianos | three electric pianos, models not stated on the list (Greg Sullivan also sampled a Wurlitzer EP203W, per a secondary page) | 21.5 MB | CC-BY-3.0 [verified list] | YES | Probably Rhodes/Wurli class; check which in the readme. |
| Pianobook BaltiWurli / Unplugged 200A / Vintage Keyboards | Wurlitzer 200A samples (Kontakt/Decent Sampler) | ? | Pianobook per-pack terms [unverified] | no | Wurlitzer 200A match, compare only. |
| PiAnnette (fisound) | Hohner Pianet T | 350 MB | Commercial | no | |
| Clavinet D6, CP-80, DX7, Casiotone 403 | NO open set found in this research | | | | Use class/other: Casio toy-keyboard packs (CK-10, SA-10, SK-1, PT-10) are free but "royalty-free", not CC; for the 403 specifically none found [unverified]. DX7 output is deterministic FM: fit against our own DX7 emulator (e.g. Dexed/MSFA, GPL) instead of recordings. |
| NSynth https://magenta.tensorflow.org/datasets/nsynth | 305,979 notes, ~1006 commercial-library instruments, pitch 21-108, 5 velocities, 4 s, 16 kHz mono; families bass, guitar, keyboard, mallet, string...; labelled acoustic/electronic/synthetic | train ~ 25-30 GB, valid 1 GB, test ~0.5 GB (sizes from memory [unverified]) | CC BY 4.0 [verified] | YES (attribution) but sources are commercial libraries, models unnamed | 16 kHz and 4 s cap: too coarse for T60 of bass/piano partials above 8 kHz; fine for class sanity checks. Not recommended. |

### 1.6 Others (not recommended)

- **RWC Musical Instrument Sound Database** https://staff.aist.go.jp/m.goto/RWC-MDB/ : 50 instruments, 3 variations each; the pledge forbids redistribution and requires a signed form; a 2026 Zenodo re-release exists https://zenodo.org/records/17170844 whose licence was NOT read [unverified]. Skip.
- **Good-sounds** (UPF): flute, clarinet, trumpet, violin, cello only; CC BY-NC 4.0 on Zenodo. No fit for our families.
- **Freesound** packs: per-file licence (CC0, CC-BY, CC-BY-NC). Useful for individual guitarrón, viola caipira, upright pizz notes; check each file page. No curated dataset found.
- **Guitarrón, viola caipira, Siodoni 2-string bass**: no open dataset found. Options: Freesound searches, YouTube solos (reference only, never shipped); the user could record their own. A commercial guitarrón library exists (name not confirmed) [unverified].

## 2. Matching datasets to our named models

| Our model | Best dataset match | Exactness |
|---|---|---|
| Fender Precision (Baixo LM first) | IDMT-SMT-Bass (3 unnamed 4-string basses, split-coil/P-class among them is NOT stated) | Class only: electric 4-string, multiple pickup settings, finger/pick/slap. Karoryfer Swagbass/Growlybass etc. CC0 for transients (their real models not confirmed). |
| Jazz Bass, StingRay | IDMT-SMT-Bass (class) | Class only; StingRay (active humbucker) is only a guess at best. |
| Upright bass | Iowa MIS Wurlitzer upright double bass (pizz+arco, anechoic); Meatbass (1958 Otto Rubner) | Class match; acoustic upright, not named model. |
| Guitarrón, Siodoni 2-string bass, Rozini viola caipira | none | Reference by Freesound/YouTube only. |
| Steinway D | Church Steinway (Pianobook), Splendid Grand, Iowa Steinway (model not verified) | Weak; MAPS software pianos unknown. |
| Yamaha C7/CFX | Salamander (C5), Headroom (C3); CFX is commercial (Garritan/VSL) | C5 closest. |
| Bosendorfer Imperial | MAESTRO/SMD Disklavier only (performances); nothing open for isolated notes | none |
| Yamaha U3 | LivingRoom Upright (CC-BY-SA), KeyPleezer | class |
| Rhodes Mark I | jRhodes3d (1977 Mark I Stage 73, NC) | model match, NC |
| Wurlitzer 200A | Pianobook BaltiWurli/Unplugged 200A (licence unverified), Greg Sullivan EP203W (secondary claim) | model match, licence needs check |
| Clavinet D6, CP-80, DX7, Casiotone 403 | none open | DX7: fit to our own emulation |
| Martin D-28, Gibson J-45, classical nylon, 12-string | GuitarSet (steel-string acoustic, hexaphonic); IDMT-SMT-Guitar acoustics | class |
| Strat | EGFxSet (Stratocaster, 5 pickup configs, CC-BY) | model match |
| Tele, Les Paul, ES-335, Jazzmaster, JEM, Danelectro | IDMT-SMT-Guitar (7 guitars, models not stated), Guitar-TECHS | class |

## 3. Recommended downloads (budget about 8 GB)

Local root: `/Users/castrot1/Desktop/LinuxMusic/refs/datasets/`.

| Priority | Name | Folder | Size | For |
|---|---|---|---|---|
| 1 | IDMT-SMT-Bass | `IDMT-SMT-Bass/` | 1.58 GB | Baixo LM electric (DONE, see below) |
| 2 | U. Iowa MIS double bass (arco+pizz) | `iowa-mis-doublebass/` | ~0.2 GB [estimate] | upright |
| 3 | Karoryfer Swagbass + Growlybass (CC0) | `karoryfer-bass/` | 0.3 GB | shippable transients |
| 4 | Karoryfer Meatbass (check licence file) | `karoryfer-meatbass/` | 0.19 GB | upright |
| 5 | EGFxSet Clean.zip | `EGFxSet/` | 0.43 GB | Guitarra LM (Strat) |
| 6 | Guitar-TECHS single notes | `Guitar-TECHS/` | 0.22 GB | Guitarra LM |
| 7 | Salamander Grand | `salamander/` | 0.4 GB | Piano LM |
| 8 | jRhodes3d + Greg Sullivan EPs | `epiano/` | 0.11 GB | Teclado LM |
| 9 | IDMT-SMT-Guitar | `IDMT-SMT-Guitar/` | 1.33 GB | Violao/Guitarra |
| 10 | TinySOL | `TinySOL/` | 1.03 GB | arco contrabass |

Total of all rows is about 5.9 GB. Skip MAPS, MAESTRO, NSynth (too large or too coarse).

## 4. Comparison audio for specific models (reference only, never shipped)

No search was run on each model; these are general known sources, to be verified.

- **Manufacturer demos** (Fender, Music Man, Gibson, Martin, Steinway, Yamaha, Rhodes/Vintage Vibe, Hohner/Clavinet): usually mixed, compressed (MP3/AAC/YouTube), with effects, room and EQ. Useful for timbre ear checks, not for T60 or transfer functions.
- **Sample libraries of the real instrument** (e.g. Rhodes Mark I via jRhodes3d; Wurlitzer 200A via Pianobook; commercial Steinway D, CFX, Imperial libraries): these are the cleanest isolated notes of named models, but the licence forbids redistribution; usable for local comparison only if you own/are licensed.
- **Freesound**: isolated single notes of Precision/Jazz/StingRay bass, Strat/Tele, guitarron, viola caipira; per-file licence; quality and gain staging vary. Search by exact model; read each file's licence.
- **YouTube**: DI/bass-only tracks and solo-instrument videos exist for the guitarron, viola caipira and the Siodoni bass; always lossy, often processed.
- **DX7**: fit against a DX7 emulation using patches (ROM1A) rather than audio.
- **Caveats overall**: compression, loudness normalisation, hidden EQ/compressors, amp/cab sims on "guitar demos", reverb on piano demos; sample rates 44.1/48 kHz; DI vs mic changes the pickup/body response; the particular instrument unit varies (strings age, setup).

## 5. Open questions

1. Which basses/pickups IDMT-SMT-Bass used: not published on the pages read; the ICASSP 2010 paper may say.
2. Meatbass, Greg Sullivan, Pianobook pack licences: read licence files after download.
3. Iowa MIS terms: the page has no licence text; commercial redistribution of excerpts is NOT safe.
4. RWC 2026 Zenodo licence and EGDB licence: not read.
