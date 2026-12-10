# Casio Casiotone 403 (CT-403) — research for the "Teclado LM" emulation

Research date: 2026-12-10. Web-only research (search plus page fetch). Marking: [CONFIRMED] = stated by a source I read; [SECONDARY] = hobbyist or catalogue page; [UNKNOWN] = not found; [INFERENCE] = my reasoning.

Summary: the web has very little primary material on the CT-403. No service manual, schematic or chip list was found. The strongest lead is that the CT-401/403/405 "400 series" are a different design from the CT-201/202 "vowel-consonant" family, and that the 403 is described as analog (organ-like voices plus analog drums). Whether Brianna Collins plays a CT-403 could NOT be confirmed.

## 1. Architecture

### Confirmed or secondary facts

| Item | Value | Source |
|---|---|---|
| Year | 1982 | https://soundprogramming.net/keyboards/casio/casio-casiotone-403 ; https://www.matrixsynth.com/2011/04/demo-casio-casiotone-ct-403-analogue.html?m=0 |
| Keys / polyphony | 49 keys, 8 notes | soundprogramming.net page above |
| Sounds / rhythms | 25 tones, 16 rhythms | soundprogramming.net page above |
| Tone bank | Same bank as the MT-60 (25 sounds); belongs to the "solid-wood Casiotone 400 series" with CT-401 and CT-405 | Matrixsynth page above |
| Performance controls | Vibrato and sustain (no hold/delay info for the 403) | soundprogramming.net |
| Speaker | One built-in mono speaker (the page lists 27 W power consumption, 771x298x118.5 mm, 8 kg) | soundprogramming.net |
| Accompaniment | 16 rhythm patterns with minimal chord and bass figures; "analog drums" praised as very full; "full bass" | Matrixsynth |
| Drums | Ringing-oscillator analog drum circuits; trim pots on the main PCB set the decay time; roughly the right third to half of the board is drum circuitry; trigger points exist | electro-music forum, owner "reve": https://electro-music.org/forum/post-251948.html [SECONDARY] |
| Voice section | Owner reports bends hardly change the timbre ("organ-like voice architecture") | same thread [SECONDARY] |

### Relation to other models

- CT-401 (1981): 49 keys, 8 notes (12 with auto chord), 14 tones (organ, flute, oboe, clarinet, trumpet, violin, cello, piano, harpsichord, celesta, accordion, electric piano, funny, frog), 16 rhythms, vibrato and vibrato delay, sustain/hold, built-in 10 W mono speaker. The catalogue states "2 oscillators producing multi-pulse square wave tones", with no filters (https://vintagesynth.com/casio/ct-401 [SECONDARY, partly doubtful]). The 403 owner says the 403 is "very similar to the 401".
- soundprogramming.net lists the 401 as using an NEC D773G CPU plus an NEC D8049C for accompaniment (https://soundprogramming.net/keyboards/casio/casio-casiotone-401/ [SECONDARY]). Treat this with caution; I could not verify it against a board photo.
- CT-201 (1980) / CT-202 (c. 1981): "vowel-consonant" synthesis: two digital waveforms mixed and passed through a static low-pass filter, with presets selecting filter settings (https://en.wikipedia.org/wiki/Vowel%E2%80%93consonant_synthesis , https://en.wikipedia.org/wiki/Casiotone). soundprogramming.net lists the CT-202 as NEC D788G/D789G (secondary, unverified).
- MT-65 and CT-405 use the uPD931 sound chip and share a main board (Robin Whittle, https://www.firstpr.com.au/rwi/casio/Casio-931-2006-06-17.txt). The CT-403 is NOT mentioned there. The CT-405 is in the 400 series, so the uPD931 is a candidate family for the 403 only by association [UNKNOWN for the 403 itself].
- Wikipedia does not cover the CT-403 or CT-405.

### Open question: which tone generator does the 403 have?

Two hypotheses [UNKNOWN, needs a board photo or service manual]:
A. Analog/semi-analog: divider-based note generation (top-octave style) with multi-pulse waveforms and per-voice envelope/filter, plus analog drums (matches the forum comments and the "analogue" label).
B. uPD931-style digital phase/step waveform chip (as in the MT-65/CT-405), plus analog drums and an analog post-chip stage.
The "no timbre change from bending, organ-like voice architecture" comment favours A, or at least a fixed-wave generator. The tone bank shared with the MT-60 and the CT-405's uPD931 favour B for the later 400-series units. Do not assume either; identify the ICs first.

Post-chip circuitry (filters, VCA, output stage, amp), exact IC part numbers, the list of the 25 tone names, vibrato rate and depth: all [UNKNOWN]. A plausible tone list can be taken from the MT-60/CT-405 user manuals, but I did not retrieve them. The soundprogramming.net page links a manual PDF at /manuals/keyboard/Casio_Casiotone_403_Manual.pdf (not read; it is a user manual, not a service manual).

Warning: many search results titled "CT-403/CTK-403/CTK-401" are later 1990s-2000s CTK keyboards (sampled, different). One audiofanzine review (piano sound, weighted keys) is almost certainly about a different instrument. Ignore it.

## 2. Primary sources

### Service manual / schematic
- No CT-403 or CT-401 service manual found online. A forum post on elektrotanya.com says the old semi-analog CT-201/CT-401/CT-701 have no manuals online [SECONDARY]. Archive.org "manualsonline" PDFs found by search belong to other, later models (CTK-530, AP-21, etc.), not the 403.
- Leads to try: weltenschule.de page on the Casiotone 401 (cited by the electro-music thread, not fetched); electro-music threads https://electro-music.org/forum/post-251948.html and post-253602; ElektroTanya, Casio Japan archive, eBay/forum owners, and photographing a real unit.
- Legality: reading a service manual that is circulated online for repair is normal; we only derive behaviour and re-implement from our own description. We do not copy or redistribute the manual or schematic into the repo. Keep it outside the repo (maybe note its hash and source in a private note).

### Patents (public, ideal sources). Not yet verified for the 403; to do on Google Patents
- Search assignee "Casio Computer Co" 1978-1982, CPC G10H 1/0008, G10H 7/00, G10H 5/00, with terms "formant", "waveform generation", "tone colour", "multi-pulse".
- Found by search, unconfirmed relevance:
  - JPS5746295A / US4406204A: Nippon Gakki (Yamaha), "fixed formant synthesis" (https://patents.google.com/patent/JPS5746295A/en) — a Yamaha filing; it shows the formant-synthesis art but is NOT Casio's.
  - JPS56140397A (Casio, 1980, "sound source circuit for voice synthesizer"), JPS5635192A "Electronic musical instrument", US4667556 (waveform memory) — listed by the search engine; their content was not read. RE31648 (a reissue) was fetched but is a scan with no readable text; I do not know what it is.
- Casio's own history page says an engineer developed vowel-consonant synthesis recreating 29 instruments (https://web.casio.com/emi/40th/philosophy/).

### Chip documentation and emulation
- MAME: `src/devices/sound/upd931.cpp` (BSD-3-Clause, Devin Acker), based on Robin Whittle's notes. Eight voices, two 16-entry 4-bit waveforms (A/B) per voice built from increment steps, envelope states Attack1/Attack2/Decay1/Decay2/Release, sustain/reverb flags, ~4.95 MHz clock with a new sample about every 8 clocks (~600 kHz), pitch table from 442 Hz at note 33, external DAC and filter control lines. TODO in the source: vibrato register. Viewed via a mirror summary (git.redump.net returned 403; raw GitHub fetched OK). Whittle's notes: https://www.firstpr.com.au/rwi/casio/Casio-931-2006-06-17.txt (uPD931 is a 42-pin chip with 4-bit nibble commands from a uPD930 CPU, 8 channels, 17-bit sum feeding an external DAC).
- MAME drivers found for Casio: CT-8000, MT-65 chip context, CTK-601, GZ-70SP. No CT-403/401 driver turned up in my searches. Licensing: the chip file is BSD-3 (we can port with attribution); other MAME files are GPL or BSD per file, so check each header and prefer reading for understanding and reimplementing.
- Whittle also wrote about CT-202 DAC modifications (synth-diy post: https://synth-diy.org/pipermail/synth-diy/2009-February/115995.html).

### Teardowns / bending
- electro-music thread above (drum trimmers, trigger points). No pinout/clock documentation for the 403 found.

### Sample libraries
- None found for the CT-403 specifically. Recordings of one exist on YouTube (the Matrixsynth demo video, 2011, played with Juno Strings). Needs a hunt on Freesound, Archive.org, Reverb listings with demos.

## 3. Brianna Collins / Tigers Jaw

- Collins is the band's keyboardist, co-vocalist and co-songwriter (Wikipedia, Discogs, https://cultishcreative.com/p/grow-your-network-brianna-collins-is-an-artist-who-just-so-happens-to-play-in-a-band-too).
- Equipboard lists her under "Keyboardist - No gear added" and shows no Casio (https://equipboard.com/band/tigers-jaw). The Equipboard CT-403 page lists no artist users (https://equipboard.com/items/casio-ct-403).
- A Rookie interview (2014, Charmer/Hum era; page returned 403 so only a search snippet) has her saying she prefers a real piano to "her Casio". No model named (https://www.rookiemag.com/2014/05/tigers-jaw-hum/).
- The New Noise interview (https://newnoisemagazine.com/interviews/quick-chat-brianna-collins-tigers-jaw/) does not mention gear.
- Result: the claim that she plays a CT-403 is NOT confirmed by anything I found; the model must be established by the user (photo of the keyboard in live shots, her Instagram, a Tigers Jaw gear/rig video). Characteristic tones/settings are [UNKNOWN]. Interviews not yet read because of 403 errors: thewaster.com, allschools.de, getalternative.com, NEPA Scene podcast ep. 109 (YouTube).
- Songs to listen to for comparison: not verified. Candidates to check by ear (unconfirmed): the band's synth/keyboard-forward records Charmer (2014), Spin (2017), I Won't Care How You Remember Me (2019), Lost on You (2026 per one interview). Do NOT use as ground truth until confirmed.

## 4. Modelling plan

Method (per docs/lm-modeling-architecture.md section 5 and the analog-classics method): circuit/chip as reference, then fitted equations play.

Step 0 — Identify. Get a CT-403 service manual or good board photos (owner forums, eBay listings with PCB photos, ask the electro-music owners); read the ICs. Confirm with a photo of Brianna's keyboard that it is a 403, 401 or 405 (the 401/403 look alike; the 405 is a uPD931 machine and would be a different emulation).

Step 1 — Tone generator as reference.
- If uPD931-family: port MAME's device (BSD-3, keep attribution) into lm-dsp as the reference model, calibrate with recordings (pitch table, waveform tables per tone, envelope rates, sustain/reverb flags). The per-tone register data (25 tones) would have to be extracted from the ROM or measured from recordings: unknown.
- If analog divider-based: model as note-divider square/multi-pulse waves, per-tone harmonic mixing (resistor-weighted sums), envelope (ADSR-like attack/decay/sustain by RC), vibrato LFO; fit from recordings and the schematic.

Step 2 — Analog post-chip stage as ngspice netlist (only if a schematic or board is available): fixed formant/low-pass filters per tone, VCA or envelope multiplier, tone/volume path, output buffer, small power amp and speaker. Fit with equations (biquad filters, soft saturation, speaker resonance and cabinet EQ) against the netlist. Without the schematic: fit to measured recordings.

Step 3 — Rhythm section (optional for "Teclado LM"): analog drums as ringing-oscillator (bridged-T or twin-T style) plus noise bursts; decay by trimmers. Low priority unless the user wants the rhythms.

Step 4 — Comparison material: clean DI recordings of a real 403 (every tone at several pitches, with vibrato and sustain on/off, sweeps of sustain), speaker-mic recordings for the speaker character, plus Tigers Jaw tracks for a sanity check (keyboard parts are mixed with other instruments, so only loose reference).

Risks / unknowns:
- Which ICs and what architecture (analog vs uPD931): undecided.
- Missing manual, so exact tone recipes and post-chip filtering are measured, not read.
- Collins's model is unconfirmed, and her settings are unknown.
- Distinguishing the 403 from CTK-403 and other later models in search results; ensure recordings are of the 1982 unit.
- Legal: re-implement from description and measurement; do not copy manual, schematic or ROM data verbatim into the repo. ROM dumps (if ever obtained) are copyrighted firmware; fitted parameters measured from audio are fine.
- Unit-to-unit variance (old caps, trimmers, aging) means the "sound of her unit" may differ from the model average.

## Sources
- https://soundprogramming.net/keyboards/casio/casio-casiotone-403
- https://soundprogramming.net/keyboards/casio/casio-casiotone-401/
- https://vintagesynth.com/casio/ct-401
- https://www.matrixsynth.com/2011/04/demo-casio-casiotone-ct-403-analogue.html?m=0
- https://electro-music.org/forum/post-251948.html
- https://www.firstpr.com.au/rwi/casio/Casio-931-2006-06-17.txt
- https://raw.githubusercontent.com/mamedev/mame/master/src/devices/sound/upd931.cpp
- https://synth-diy.org/pipermail/synth-diy/2009-February/115995.html
- https://en.wikipedia.org/wiki/Casiotone
- https://en.wikipedia.org/wiki/Vowel%E2%80%93consonant_synthesis
- https://web.casio.com/emi/40th/philosophy/
- https://patents.google.com/patent/JPS5746295A/en
- https://equipboard.com/band/tigers-jaw , https://equipboard.com/items/casio-ct-403
- https://www.rookiemag.com/2014/05/tigers-jaw-hum/ (snippet only)
- https://newnoisemagazine.com/interviews/quick-chat-brianna-collins-tigers-jaw/
