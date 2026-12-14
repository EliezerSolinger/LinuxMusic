# Baixo LM: models beyond the Precision (research data)

Research date: 2026-12-14. Purpose: the numbers and gaps for six more bass models, in the template of `docs/baixo-lm-precision.md`. Read first: `docs/baixo-lm-precision.md`, `docs/pickup-simulation.md` (1.6, 1.10), `docs/lm-modeling-architecture.md` 3.1-3.3 (presets over presets, `ModelPreset::over`).

The Rust data for the electric models and the placeholders is in `crates/lm-modeling/src/models/` (`mod.rs`, `jazz_bass.rs`, `stingray.rs`, `hofner_500_1.rs`, `upright.rs`, `guitarron.rs`, `siodoni_2.rs`). Tests: `cargo test -p lm-modeling --lib models` (6 tests, all pass).

Marking:

- **[src]** read in a source fetched during this research (URL given). Fetched pages: Wikipedia (Fender Jazz Bass, Music Man StingRay, Höfner 500/1, Double bass, Guitarrón mexicano), the Seymour Duncan StingRay preamp page.
- **[listing]** retailer or vintage-dealer listing, from a search summary; anecdotal for specs.
- **[forum]** forum text; anecdotal.
- **[calc]** computed here from the cited inputs.
- **[brief]** the user's brief for this task (not a published source).
- **[unverified]** claimed by a source or the brief, not confirmed by a second source.
- **[guess]** not published anywhere read here; a placeholder to be measured or replaced.

Two rules the Rust files follow: a published value is stored with its source in a comment; a guess is stored with `[guess]`. Where nothing is known, the field is left at the component root default and the file says so (a root default is not a fact about the instrument).

---

## 1. Fender Jazz Bass, '60s (`bass.jazz-1960`)

Sources: [src] https://en.wikipedia.org/wiki/Fender_Jazz_Bass (fetched); [listing] vintage listings for a 1964 example and a 1965 sunburst, search results; [src, via docs/pickup-simulation.md 1.6] Fender '62-style set DCR and inductance.

### Geometry and construction

- Scale 34 in (0.8636 m). [src] infobox lists 34 in for the model; [listing] 1964 and 1965 examples both 34 in.
- Frets: 20 [listing: 20 frets; reissues 20].
- Nut width: 1.5 in (38.1 mm) on the 1960s originals [listing: 1964 "1-1/2""]. Not a `NeckDef` field: a gap.
- Fingerboard radius: 7.25 in [listing]. Not a `NeckDef` field: a gap.
- Neck: maple; board rosewood on early examples; bound rosewood with pearloid dots from 1965/66 [listing]. The code uses `NECK_MAPLE_BASS_34_20` (rosewood board).
- Body: alder for most Jazz Basses before the early 1970s [src, Wikipedia; 1960 not named]. Code: `BODY_SOLID_ALDER_BASS`.
- Launch: 1960 as the "Deluxe Model", borrowed design elements from the Jazzmaster; renamed Jazz Bass [src].
- Neck narrower at the nut than the Precision [src, qualitative].

### Pickups

- Two single coils, two pole pieces per string [src]. Magnet Alnico 2 [src: `pickup-simulation` 1.6, Fender '62-style set].
- Pickup spacing 3.6 in (91 mm) centre to centre, 1960 to 1970 [src, Wikipedia]. Used for the neck position relative to the bridge one.
- Neck pickup: DCR 7.25 kOhm, L 3.2 H; bridge: DCR 7.5 kOhm, L 3.35 H [src, Fender Pure Vintage '62 Jazz set, via `docs/pickup-simulation.md` 1.6]. Used as `JAZZ_NECK_SINGLE` and `JAZZ_BRIDGE_SINGLE`.
- Positions from the bridge: **not published in any source read**. The code uses 0.09 (bridge) and 0.09 + 91/863.6 = 0.195 (neck) [guess for the bridge, calc for the neck].
- Conflict: `components::JAZZ_SETUP` places the pickups at 0.09 and 0.25, which is 138 mm apart, not 91 mm. Not changed here (the components file is another agent's scope); the new model uses 0.195.

### Wiring (the brief: volume, volume, tone)

- Layout: two volumes (one per pickup) and one tone. [src, Wikipedia: stacked volume and tone pots per pickup in 1960, a third tone knob in late 1961]; [listing/wiring summaries: volume-volume-tone from 1963]. Conflict on the year of the layout change (late 1961 vs 1963). The brief asks for the volume-volume-tone layout; the model uses it, with one tone on the bridge unit.
- Pots: 250k audio [listing: CTS 250k audio, two volume and one tone].
- Tone cap: 0.047 uF [wiring summaries; "standard" for vol-vol-tone]. The `pickup::presets::JAZZ_WIRING` in the repo uses **22 nF** and a bridge/neck/both selector, which is not this layout: a conflict, left untouched (other agent's file). Period value per year: not verified.
- Output: 1/4 in.

### Strings

- The stock strings of the 1960s are not published. Code: `ROUNDWOUND_NICKEL_045_105` [guess].

### Playing traits

- "The Jazz Bass has a bright sound, with more high end than the Precision Bass"; suits slap and fingerstyle [src, Wikipedia]. The designers aimed it at upright players [src, Wikipedia].

### Constants

| Constant | Value | Unit | Source | Conf. |
|---|---|---|---|---|
| Scale | 863.6 | mm | [src] 34 in | H |
| Frets | 20 | count | [listing] | M |
| Nut width | 38.1 | mm | [listing] 1-1/2 in | M (not a field) |
| Fingerboard radius | 7.25 | in | [listing] | M (not a field) |
| Pickup count / type | 2 single coils | - | [src] | H |
| Pole pieces per string | 2 | count | [src] | H |
| Pickup spacing (bridge to neck) | 91 | mm | [src] 3.6 in | H |
| Bridge pickup DCR / L | 7.5 k / 3.35 | ohm / H | [src] Fender '62-style set | M (reissue set) |
| Neck pickup DCR / L | 7.25 k / 3.2 | ohm / H | [src] same | M |
| Magnet | Alnico 2 | - | [src] same | M |
| Bridge pickup position | 0.09 | fraction of scale | [guess] | L |
| Neck pickup position | 0.195 | fraction of scale | calc from 91 mm | M |
| Volume pots | 2 x 250k audio | ohm | [listing] | M |
| Tone pot | 250k audio | ohm | [listing] | M |
| Tone cap | 0.047 | uF | [listing], period value X | M |
| Body | alder | - | [src] | M |
| Strings | nickel roundwound 45-105 | - | [guess] | L |

### Framework gaps (Jazz)

1. Nut width and fingerboard radius: no fields in `NeckDef` (needed for fret and string geometry at the nut).
2. Shared tone: the vol-vol-tone circuit has one tone on two hot nodes; the wiring schematic gives a tone to one unit only. A shared-tone (or two tones with one pot) form is needed to be exact.
3. Pickup position truth: the bridge pickup's real distance is not published; a bench measurement of a '60s Jazz is needed.
4. A fix to `components::JAZZ_SETUP` (0.25 neck, 138 mm spacing) and `pickup::presets::JAZZ_WIRING` (22 nF, selector) is needed for the old `JAZZ_RIG`; the new model does not use them.

---

## 2. Music Man StingRay, 1976 (`bass.stingray-1976`)

Sources: [src] https://en.wikipedia.org/wiki/Music_Man_StingRay (fetched); [src] https://www.seymourduncan.com/?p=56483 (Music Man active preamp page, fetched: 9 V battery, bass/mid/treble controls, push-pull slap switch, two 9 V batteries in series for headroom; the frequency charts are images, not in the text); [forum] Ernie Ball forum and DIY Audio threads (search summaries); [listing] Reverb vendor page for a clone of the pre-Ernie Ball 2-band preamp (seller claims).

### Geometry and construction

- Scale 34 in (0.8636 m). Not stated in the Wikipedia article for 1976; [listing] modern StingRay 34 in. Taken as the same [guess for 1976].
- Frets, neck, body, finish for 1976: not stated in the sources read. Code: 20-fret maple neck, alder body [guess]. Wikipedia: "3+1" tuner headstock, egg-shaped pickguard [src].
- Bridge: large barrel saddles [src, Wikipedia, qualitative]. Code: Fender steel bridge layer [guess for mass, break angle].

### Pickup

- One single, unusually large humbucker, placed closer to the bridge than on a Precision [src].
- Coils wired in parallel: each coil feeds the electronics independently [src, Wikipedia]. Code: `CoilWiring::ParallelHumbucking`, selector mode `CoilMode::Parallel`.
- Magnets: Alnico first, later ceramic; the year of the change is not given [src]. Code: Alnico 5 [guess].
- Pole pieces: "uniquely-large" [src]. Code: pole radius 2.5 mm [guess].
- Position from bridge: 0.12 of scale [guess].
- DCR, inductance, aperture: not published in any source read. Code: 8 kOhm, 4 H, 130 pF, aperture 14 mm [guess]. A measurement is needed.

### Preamp (active EQ)

- Active preamp, powered by a 9 V battery [src, Wikipedia; Seymour Duncan page for the current replacement: "a single 9v battery in the control cavity", two 9 V in series for more headroom].
- **Conflict**: `docs/pickup-simulation.md` 1.6 and `pickup/preamp.rs` (doc comment: "18 V battery gives roughly 8 V") assume an 18 V battery. The sources read say 9 V for the 1976 unit. The 18 V figure may come from a later (Ernie Ball era) unit; not verified either way. Do not use 18 V for 1976 until a source is found.
- Bands: the first version had 2 bands (bass and treble); a third (midrange) was added later, year not given [src, Wikipedia]. The Seymour Duncan page describes bass, midrange and treble controls [src].
- Published curves for the 1976 unit: **none found**. Two figures exist, both weak:
  - [listing, seller claim] a clone of the pre-Ernie Ball 2-band preamp: treble +20/-16 dB at 10 kHz; bass +14/-7 dB at 40 Hz; the bass boost rises without flattening; the cut flattens at 30-100 Hz.
  - [forum, Ernie Ball forum; a 3-band current design] midrange centred near 500 Hz; treble falls 6 dB/octave below about 12 kHz; no flat detent on the bass/treble knobs.
- Sealed in epoxy [src].
- The model's EQ is therefore NOT encoded. The framework has the `pickup::preamp::ActivePreamp` type (shelves, a mid peak, headroom), but a `ModelPreset` has no preamp slot (gap). The constants to fill in are the bass shelf (about 40 Hz, +14/-7 dB by the seller claim), the mid peak (about 500 Hz, range unknown), the treble shelf (about 10 kHz, +20/-16 dB by the seller claim) and the headroom (9 V supply: a few volts, not measured).

### Wiring

- One humbucker, one volume (passive pot ahead of the preamp, 250k audio [guess]), no passive tone (the EQ is active). Code: `STINGRAY_WIRING`.

### Strings and playing

- Strings: 45-105 round nickel [guess]. The 1976 stock set is not in the sources read.
- Sound: "deeper lows than a Precision Bass, scooped mids, and bright, snappy highs", "often credited" [src, Wikipedia]. The preamp "allowed for a more powerful signal and a wider frequency response" [src].
- Slap switch: the push-pull slap contour on the current preamp [src, Seymour Duncan]; whether 1976 had it is not stated.

### Constants

| Constant | Value | Unit | Source | Conf. |
|---|---|---|---|---|
| Scale | 863.6 | mm | [src] modern; 1976 [guess] | M |
| Frets | 20 | count | [guess] | L |
| Pickup count / type | 1 humbucker, parallel coils | - | [src] | H |
| Pole pieces | large | - | [src] qualitative | M |
| Magnet | Alnico 5 (then ceramic) | - | [src] order only; [guess] | L |
| Pickup position | 0.12 | fraction of scale | [guess], "closer to the bridge" [src] | L |
| DCR / L / C_w / aperture | 8 k / 4 H / 130 pF / 14 mm | - | [guess] | X |
| Preamp supply | 9 | V | [src] Wikipedia, Seymour Duncan | M (conflict with 18 V in repo docs) |
| Preamp bands | 2 (bass, treble) first; 3 later | - | [src] | M |
| Bass shelf | about 40 Hz, +14/-7 dB | - | [listing] seller claim of a 2-band clone | L |
| Treble shelf | about 10 kHz, +20/-16 dB | - | [listing] seller claim | L |
| Mid peak | about 500 Hz, range unknown | - | [forum] (current 3-band) | L |
| Volume pot | 250k audio | ohm | [guess] | L |
| Strings | nickel roundwound 45-105 | - | [guess] | L |
| Bridge | steel, barrel saddles | - | [src] qualitative | M |

### Framework gaps (StingRay)

1. Active preamp slot in `ModelPreset` (with `pickup::preamp::ActivePreamp` constants and the three controls). Without it the model is a passive humbucker: the defining part of the StingRay is missing.
2. Supply voltage and headroom: the 9 V vs 18 V conflict must be settled first.
3. Measured EQ curves for the 1976 unit (a bench sweep of an original or a period-correct clone), or a documented fit.
4. The parallel humbucker in the wiring: the adapter's split of a humbucker's totals in parallel mode was not checked against a source (no source found).

---

## 3. Höfner 500/1 "violin bass" (`bass.hofner-500-1`)

Sources: [src] https://en.wikipedia.org/wiki/Höfner_500/1 (fetched); [listing] Thomann and Gear4music listings (modern reissues: 22 frets, 42 mm nut, 760 mm scale, "2 Staple humbuckers" on the Artist model, H511B); [listing] a 1966 500/1 (nut 1 9/16 in, "Höfner Nova-Sonic humbucking"); [brief] flatwound stock, rhythm/solo and bass switches.

### Geometry and construction

- Scale 30 in: 760 mm in the listings and the Wikipedia infobox [src]; 762 mm is 30 in exactly. The code uses 0.760 m, the sourced figure.
- Frets: 22 on the modern models [listing]; the 1966 example not stated. Code: 22.
- Nut width: 42 mm on the modern models [listing]; 1 9/16 in (39.7 mm) on a 1966 example [listing]. Not a `NeckDef` field: a gap.
- Neck: maple; fingerboard rosewood [src, Wikipedia: "The fretboard is traditionally made of rosewood"].
- Body: hollow, "lacking soundholes"; spruce top and maple back and sides [src]. Code: maple body layer (back and sides), mass 1.8 kg [guess]. **The spruce top and the air cavity are not modelled.**
- Bridge: adjustable ebony bridge with a metal tailpiece [src]. Code: Fender steel layer [guess] (a gap for the tailpiece).
- Colours: sunburst, black, laurel, rosewood [src].

### Pickups

- Two humbuckers, Höfner 511B [src, Wikipedia infobox; listings: "2 Staple humbuckers" on the Artist model]. Name conflict: "staple" is the vintage single-coil-like style in some descriptions, and the 1966 listing says "Nova-Sonic humbucking". Type treated as humbucking [src] with the magnet and values [guess].
- Layout [src]: before 1962 both pickups sat together near the neck heel; in 1962 the second moved up against the bridge. Code: post-1962 layout, bridge 0.12 and neck 0.26 of the scale [guess].
- DCR, inductance, magnet: not published in any source read. Code: 7 kOhm, 3.5 H, Alnico 2 [guess].

### Controls and wiring

- [src, Wikipedia] "two rotary knobs, as well as three sliding knobs, controlling tone and pickup selection."
- [brief] two volumes, a rhythm/solo switch, a bass on/off switch. This does not match the Wikipedia text (which mentions tone and pickup selection). Code: two volumes (250k audio [guess]), no tone, a three-position selector (both, neck/rhythm, bridge/solo) [guess]. The bass on/off is not modelled (gap).

### Strings

- Flatwounds stock [brief; not verified]. Code: the components' flatwound layer, with its tension re-derived for the 760 mm scale from the same linear density (Mersenne): 0.0368 kg/m x (2 x 0.760 x 41.203)^2 = about 144 N (32 lbf) [calc]. The gauge and density are the flatwound guess.

### Playing traits

- Short scale: "bassier tone with less definition and sustain" [listing, retailer].
- McCartney, 1961 (Stuart Sutcliffe lent his bass; McCartney bought the Höfner, partly for its symmetry for a left-handed player; a left-handed 500/1 was not sold at the time, so his was custom-built); used with the Beatles until 1965, last appearance on the 1969 rooftop concert [src, Wikipedia].
- 1955 design by Walter Höfner; first shown at the Frankfurt Music Fair in early 1956 [src].

### Constants

| Constant | Value | Unit | Source | Conf. |
|---|---|---|---|---|
| Scale | 760 | mm | [src] listings, Wikipedia | H |
| Frets | 22 | count | [listing] modern | M |
| Nut width | 42 | mm | [listing] modern; 39.7 on 1966 | M |
| Body | hollow, spruce top, maple back and sides | - | [src] | H (qualitative) |
| Body mass | 1.8 | kg | [guess] | X |
| Pickups | 2 x 511B humbucker | - | [src] name, [listing] | M (type conflict) |
| Pickup positions | 0.12 (bridge), 0.26 (neck) | fraction | [guess] | L |
| DCR / L / magnet | 7 k / 3.5 H / Alnico 2 | - | [guess] | X |
| Volume pots | 2 x 250k audio | ohm | [guess] | L |
| Tone | none in code | - | [src] says tone exists: conflict | X |
| Strings | flatwound, 30 in tension | - | [brief], [calc] | L |

### Framework gaps (Höfner)

1. Hollow body: an air cavity and a spruce top plate (body radiation, the cavity's Helmholtz resonance, and the top's modal set). `BodyDef` is a solid body. This is the biggest gap: on a hollow bass the body's admittance and radiation shape the tone far more than on the solid bodies (as the brief says).
2. Nut width and the tailpiece as a termination: no fields.
3. Tone circuit: the sources say there is a tone control, the brief does not; one of the two must be settled.
4. Pickup values: no published DCR or inductance for the 511B; a measurement of an original is needed.

---

## 4. Upright (double) bass (`bass.upright`, placeholder)

Sources: [src] https://en.wikipedia.org/wiki/Double_bass (fetched); [src] Wikipedia, scale length (orchestral basses 1050-1100 mm, via search summary); [listing] Thomann 3/4 at about 105 cm; [forum] TalkBass threads (1065 mm; scale-length variation by maker, forum opinion).

### Known

- String length 105 cm (41.3 in) for this model [brief]. Orchestral range about 41.3-43.3 in [src, search summary]; 3/4 basses about 105 cm [listing].
- 4 or 5 strings (3 and 6 exist; older basses had 3) [src]. Tuning E-A-D-G (lowest first), fourths; solo instruments often a whole tone higher; a C extension exists [src].
- Strings: gut (largely replaced by steel), steel, nylon; wound strings reach low notes in a smaller diameter [src]. Gut still used in baroque, rockabilly, traditional blues and bluegrass [src].
- Pizzicato (the norm in jazz, blues, rockabilly) and arco [src].
- Amplification: a piezo pickup through a 1/4 in cable; rockabilly players often use piezo plus a condenser mic [src]. Concerto work may use acoustic enhancement [src].
- Body: about 180 cm scroll to endpin for a full size [src]. Body dimensions and mass: not in the sources read. The body slot holds the spruce top (the only body wood the components know); the back and sides are maple [general, not from a source read]; the mass is not set.

### Not in the code (and why)

- Strings: no gut or steel layer in `components` (the nylon and steel layers are for guitars). Left at the root default, which is NOT this instrument's string set.
- Pickups: none. The piezo option is a second rig; a `ModelPreset` holds one rig.
- Mics: `ModelPreset` has no mic slot.
- Fretless: `FRETS` = 0, and the neck layer uses 0 frets. The ebony board is not in `Wood` (gap); the board is left at the root default.

### Constants

| Constant | Value | Unit | Source | Conf. |
|---|---|---|---|---|
| String length | 1050 | mm | [brief] 105 cm | H (brief) |
| Strings | 4 (or 5) | count | [src] | H |
| Tuning | E1 A1 D2 G2 | - | [src] | H |
| Frets | 0 | count | [src] fretless | H |
| Body dimensions, mass | not published here | - | X | X |
| Strings (gut/steel) | not in components | - | gap | X |
| Piezo | 1/4 in output | - | [src] | M |

### Framework gaps (upright)

1. Acoustic stage (the body's radiation, the room, the mics): `docs/lm-modeling-architecture.md` 2.9 and 4.14 describe it; it is a stub.
2. Gut and steel string sets with the bowed and plucked exciters (the bow exciter exists in `excite/bow.rs`; the string set does not).
3. Two rigs (piezo and mic) on one model; a mic slot in `ModelPreset`.
4. Ebony in `Wood`; an acoustic body with its own top and back, and the mass.

---

## 5. Mexican guitarrón (`bass.guitarron`, placeholder)

Sources: [src] https://en.wikipedia.org/wiki/Guitarr%C3%B3n_mexicano (fetched: six strings, tuning, materials, body description, technique); [listing] a museum catalogue entry for a Luis Sevillano instrument (43.5 x 18.75 x 12 in, one example, not a spec); search results (Grokipedia: 95-100 cm overall, 20 cm depth; Wikipedia talk: about 1.5 m, unsourced).

### Known

- Six strings, re-entrant tuning A1 D2 G2 C3 E3 A2 [src]. Pitch does not rise monotonically along the strings.
- Strings: nylon on the high three, wound metal on the low three [src].
- Fretless; plucked, two strings at a time, in octaves; the left hand fingers, the right hand plucks with index, middle and thumb; stay on or just ahead of the beat [src].
- Body: "a very large, deep-bodied" six-string acoustic bass; two angled back panels forming a shallow V; cedar sides and back, tacote top [src]. Loud enough unamplified for small venues [src].

### Not known

- Scale length and string lengths: no source read gives them (the search and the fetch both failed). `SCALE_M` = `None`.
- Overall dimensions: the sources conflict (95-100 cm vs 110 cm (one catalogue) vs about 150 cm (unsourced talk-page estimate)). None is used.
- Pickups: none mentioned [src].

### Constants

| Constant | Value | Unit | Source | Conf. |
|---|---|---|---|---|
| Strings | 6 | count | [src] | H |
| Tuning | A1 D2 G2 C3 E3 A2 | - | [src] | H |
| Materials | nylon (high 3), wound metal (low 3) | - | [src] | H |
| Frets | 0 (fretless) | count | [src] | H |
| Scale length | unknown | mm | X | X |
| Overall dimensions | conflicting | mm | X | X |

### Framework gaps (guitarrón)

1. Scale (and per-string lengths for a mixed nylon/wound set): needed for tension and the pitch of each string. Needs a builder's spec or a measured instrument.
2. Acoustic body (the large V-back, cedar and tacote) and its radiation: the acoustic stage.
3. A mixed string set (nylon trebles, wound basses) in the string layers.

---

## 6. Siodoni Luthieria, 2-string handmade bass, Brazil (`bass.siodoni-2`, placeholder)

Sources: none found. Searches: "Siodoni Luthieria baixo 2 cordas Brasil" (no mention of the maker; results were generic Mercado Livre, OLX and a USP paper on six-string basses), and "Siodoni luthier baixo instagram" (no handle or profile found; Brazilian luthiers that surfaced, Milton Cavalcanti and Murilo Ferreira, are not this maker). No public scale, pickup, tuning or wiring was found.

### Known (brief)

- Handmade, two strings, Brazil, the maker's handle @siodoni [brief]. Two-string basses are rare; a custom order is likely [guess from the search result context].

### Code

- `STRINGS` = 2 [brief]. `SCALE_M` = `None`. Every other slot is unset: the model holds only the name, the maker and the string count, and nothing is presented as a spec.

### Needed from the maker

Scale and string gauges, tuning, the body wood and construction, the pickup type and its position, the wiring, the bridge and nut. The maker can be asked directly (Instagram @siodoni, as the brief gives it).

---

## Constants summary and status

| Model | Scale | Frets | Pickups | Wiring | Preamp | Body | Status |
|---|---|---|---|---|---|---|---|
| Jazz Bass '60s | 34 in [src] | 20 [listing] | 2 single coils, Alnico 2 [src] | vol, vol, tone; 250k; 0.047 uF [listing] | none | alder [src] | electric, built; positions guessed |
| StingRay 1976 | 34 in [src, modern] | 20 [guess] | 1 humbucker, parallel [src] | 1 volume [guess] | active, 9 V [src]; EQ curves none published | solid [guess] | electric, built without the preamp |
| Höfner 500/1 | 760 mm [src] | 22 [listing] | 2 x 511B [src name] | 2 volumes, rhythm/solo [brief] | none | hollow, spruce top + maple [src] | electric, built; hollow body not modelled |
| Upright | 1050 mm [brief] | 0 [src] | none (piezo option) | none | - | spruce top [src] | acoustic placeholder |
| Guitarrón | unknown | 0 [src] | none [src] | - | - | large V-back [src] | acoustic placeholder |
| Siodoni 2 | unknown | unknown | unknown | unknown | - | unknown | placeholder, nothing published |

## What the framework still lacks (summary)

1. **Active preamp slot** (StingRay, and any active bass): `ModelPreset` has no slot; `pickup::preamp::ActivePreamp` exists but is not reachable from a model. Also the supply voltage (9 V vs 18 V conflict).
2. **Hollow body** (Höfner): an air cavity and a top plate; the body's radiation and admittance. `BodyDef` is solid only.
3. **Acoustic stage and mics** (upright, guitarrón): the stage is a stub; `ModelPreset` has no mic slot, and a model holds one rig (no piezo + mic).
4. **Gut, steel and mixed string sets** (upright, guitarrón): no layers.
5. **Neck nut width and fingerboard radius** (Jazz, Höfner): `NeckDef` has neither; both matter for the nut and the fret geometry.
6. **Shared tone** (Jazz vol-vol-tone): one tone on two hot nodes is not expressible in the wiring schematic (a tone belongs to one unit).
7. **Bass on/off and rhythm/solo** (Höfner): a bass cut switch is not modelled; the rhythm/solo is a selector position [guess].
8. **Ebony and other woods** (upright): `Wood` has no ebony.
9. **Existing component values to revisit** (not changed; other agent's scope): `components::JAZZ_SETUP` (0.25 neck, 138 mm spacing vs 91 mm source), `pickup::presets::JAZZ_WIRING` (22 nF and a selector, vs the 1960s vol-vol-tone with 0.047 uF), `components::PRECISION_SETUP` at 0.2 (the Precision doc's forum-based estimate is 0.165 of scale).

## Notes on the code (for the reviewer)

- New files only, plus one `pub mod models;` line in `lib.rs`. No component or preset file was changed.
- `models/mod.rs` holds the shared schematic builder (pads the fixed-size arrays of `WiringSchematic` from the used prefix), the acoustic `ControlSpec`, and the six tests.
- Tests (`cargo test -p lm-modeling --lib models`, 6 pass): every model resolves within the depth limit; the electric models set every slot they describe (no slot left at the root default); pickups sit bridge-first and inside the scale; each rig's wiring has as many units as pickups; the placeholders hold only their known fields; the scales match the sources.
- The full `cargo test -p lm-modeling --no-fail-fast` run: all pass except two in `tests/polarisation.rs` (`a_flatwound_variation_and_age_come_from_one_string_set_call`, `single_polarisation_render_is_bit_identical_to_before`). Those belong to the string-polarisation work in progress, not to these files.
