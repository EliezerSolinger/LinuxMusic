# Fruity Limiter / Fruity Compressor: knob ranges, units, tapers, defaults

Research date 2026-12-14. Confidence tags: [IL] Image-Line manual; [RE] reverse-engineered file format (DawVert open-source FLP converter, raw stored integers); [tut] tutorial statement; [forum] forum post; [inf] my inference. No source was found that transcribes the hint bar for any knob other than CEIL and GAIN. YouTube transcripts were not reachable through search.

DawVert sources used (GitHub, DawVert/DawVert, main branch):
- Parameter dataset: https://github.com/DawVert/DawVert/blob/main/data_main/dataset/fl_studio.dset
- Binary struct layout: https://github.com/DawVert/DawVert/blob/main/data_main/datadef/fl_studio.ddef
- Fruity Compressor unit scaling: https://github.com/DawVert/DawVert/blob/main/plugins/plugconv/universal__n_flstudio.py

## Fruity Limiter: per-control ranges, units and defaults

### Takeaway
Only a few numbers are documented: SUSTAIN 0 to 1000 ms, CURVE 1 to 8, THRESH max 0 dB, CEIL max +12 dB, gate GAIN default 100 %, and one 2012 tutorial's claim that the start-up state is CEIL 0.0 dB with GAIN +5.5 dB. The reverse-engineered state format gives the raw integer maxima of every parameter. It also shows that the limiter stores separate attack and release CURVE values. No source confirms an infinity stop on RATIO, and none gives minimums for GAIN, CEIL or THRESH.

### Cited Findings
**Stored state layout [RE].** The plugin state is a list of 32-bit ints in this order: (unnamed/version), gain, sat, limiter_ceil, limiter_att, limiter_att_curve, limiter_rel, limiter_rel_curve, limiter_sus, comp_thres, comp_knee, comp_ratio, comp_att, comp_rel, comp_att_curve, comp_sus, noise_gain, noise_thres, noise_rel. Then the same 18 values again with an `s_` prefix (the A/B "spare state"), then visual_scroll_speed and two unknown bytes. — [fl_studio.ddef](https://github.com/DawVert/DawVert/blob/main/data_main/datadef/fl_studio.ddef)

**Raw integer maxima [RE]** — [fl_studio.dset](https://github.com/DawVert/DawVert/blob/main/data_main/dataset/fl_studio.dset). DawVert does not record minimums, defaults or the scaling to dB/ms for the limiter.

| Raw param (DawVert name) | Raw max |
|---|---|
| gain ("Gain") | 2000 |
| sat ("Soft Saturation Threshold") | 1000 |
| limiter_ceil | 2000 |
| limiter_att / limiter_rel / limiter_sus | 10000 each |
| limiter_att_curve / limiter_rel_curve | 8 each |
| comp_thres / comp_knee / comp_ratio | 1000 each |
| comp_att / comp_rel / comp_sus | 10000 each |
| comp_att_curve | 8 |
| noise_gain / noise_thres | 1000 each |
| noise_rel | 10000 |
| flags: 0.2_limiter_safety, mode (COMP/LIMIT tab), sidechain_number, visual_* | bool |

**Documented values per control**

| Control | Range / unit found | Default found | Source / confidence |
|---|---|---|---|
| GAIN (purple, shared) | unit dB (readout "0.0 dB" in upper-left display) | **+5.5 dB at start-up**: "defaults upon start-up is at a 5.5 dB boost" | [Blancer/Audiotuts 2012](https://blancer.com/tutorials/410906/understanding-your-fruity-limiter/) [tut]. The manual's overlapping markers at 0 dB contradict this (see Inferences). |
| SAT | threshold, no unit; "defaults to being muted" (no saturation) | off/muted | [Blancer 2012](https://blancer.com/tutorials/410906/understanding-your-fruity-limiter/) [tut] |
| CEIL | max +12 dB ("ceiling level to the maximum (+12 dB)"); min not found | **0.0 dB**: "This knob's default value is 0.0 dB" | max [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm); default [Blancer 2012](https://blancer.com/tutorials/410906/understanding-your-fruity-limiter/) [tut]. "Set Ceil to 0.0 dB" [music-prod](https://music-prod.com/tutorials/fl-studio/how-to-use-fruity-limiter) [tut] |
| LIMIT ATT | ms; 0 ms = no look-ahead/latency; raw max 10000 | not found. Forum thread "Fruity Limiter default attack setting": "8 ms really..." (truncated) | [IL](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm); [forum p=1373462](https://forum.image-line.com/viewtopic.php?p=1373462) [forum, weak] |
| LIMIT REL | ms; raw max 10000 | not found | [IL], [RE] |
| LIMIT CURVE | 1 (immediate) to 8 (slow); stored as separate att_curve and rel_curve | not found for LIMIT | [IL], [RE] |
| LIMIT SUSTAIN | 0 to 1000 ms; raw max 10000 | not found | [IL], [RE] |
| COMP THRESH | max 0 dB = compressor off; min not found | not found | [IL] |
| COMP RATIO | below 1:1 expands; "Raise Ratio above 1:1" to compress; max not found; infinity stop **not found** in any source | not found | [IL]; [r-loops](https://r-loops.com/blog/sidechain-808-fl-studio-fruity-limiter/), [flstudiopro](https://flstudiopro.com/fruity-limiter-compression/) [tut]. 20:1 is used in a forum post ("even with a 20:1 ratio") — [forum p=2034718](https://forum.image-line.com/viewtopic.php?p=2034718) |
| COMP KNEE | soft to hard, no unit; raw max 1000 | not found | [IL], [RE] |
| COMP ATT / REL | ms; raw max 10000 each | not found | [IL], [RE] |
| COMP CURVE | 1 to 8; one stored value (comp_att_curve) | **1** ("1 (the default)") | [mixelite](https://mixelite.com/blog/fruity-limiter-sidechain/) [tut] |
| COMP SUSTAIN | 0 to 1000 ms | not found | [IL] |
| GATE GAIN | %; 100 % = no gating; raw max 1000 | **100 %** ("the default 100%, i.e. no gating") | [IL] |
| GATE THRESH | unit not found; raw max 1000 | not found | [RE] |
| GATE REL | unit not found; raw max 10000 | not found | [RE] |
| 0.2 dB compressor safety | toggle, adds −0.2 dB headroom | not found | [IL], [RE] |

**Other numbers in the manual [IL]** — [manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm):
- CURVE illustration example: "the attack was set to 1 ms and release 550 ms".
- Limiting defined as "compression ratios greater than 10:1".
- Activation: you must lower THRESH below the peaks "and increase the RATIO".

**Commonly quoted settings (not defaults) [tut]**
- Sidechain ducking: ratio about 4:1, attack about 1 to 5 ms, release about 80 to 150 ms. — [soundshaper](https://www.soundshaper.org/blog/how-to-sidechain-in-fl-studio)
- Ducking with CEIL at +12 dB to keep the limiter out of the way, and CURVE 1. — [mixelite](https://mixelite.com/blog/fruity-limiter-sidechain/)
- General compression: "Set the ratio between 2 and 4". Release should be "30 ms or more"; "3 or 5 ms" causes clicks. Drum loop at threshold about −22 dB, ratio about 1.6:1. — [mixelite compressor guide](https://mixelite.com/blog/how-to-use-a-compressor-like-a-pro-fl-studio-guide/)
- Ceiling −2 dB as a personal safe value. — [Blancer 2012](https://blancer.com/tutorials/410906/understanding-your-fruity-limiter/)
- The −0.3 dB master ceiling in tutorials refers to Maximus, not Fruity Limiter. — [mixelite compressor guide](https://mixelite.com/blog/how-to-use-a-compressor-like-a-pro-fl-studio-guide/)
- A Brainscape card on FL manual 19 gives a "2.0 ms" default attack, but for **Maximus** (MASTER band), not Fruity Limiter. — [Brainscape](https://www.brainscape.com/flashcards/fl-manual-19-limiter-maximus-8369138/packs/14067325)

### Inferences
- Time-knob resolution [inf]: raw max 10000 for SUSTAIN matches the documented 0 to 1000 ms. That suggests time parameters are stored in 0.1 ms steps, so ATT/REL/SUSTAIN would reach 1000 ms. This is the same encoding as the Fruity Compressor's attack, see below. It is not confirmed for ATT/REL: they could be stored with another scaling.
- CEIL and GAIN raw 0..2000 [inf]: with CEIL max +12 dB, a 0.01 dB step would give a span such as −8..+12 dB. A non-linear (dB-of-linear-gain) map is equally possible. The minimum is unknown. Do not hard-code a guess as fact.
- The THRESH, KNEE, RATIO, SAT and gate parameters (raw 0..1000) are likely normalised 0..1 knob positions with an internal taper [inf]. So the displayed ratio range cannot be read from the file format.
- Separate limiter att/rel curves are stored but the UI shows one CURVE knob [RE vs IL]. The compressor stores only one curve. Juicy can store one curve but should keep room for two.
- Default factory state [inf]: the manual's activation wording ("lower THRESH ... and increase the RATIO") and the tutorials' "raise Ratio above 1:1" imply the initialised compressor is off: THRESH 0 dB, RATIO 1:1. The manual's statement that the GAIN/CEIL/THRESH markers overlap at defaults implies GAIN 0 dB, CEIL 0 dB, THRESH 0 dB. This contradicts Blancer's +5.5 dB GAIN. That claim may describe FL's old default Master-track template state rather than the plugin's reset state (unverified).
- GAIN in LIMIT mode is called "input gain" by mixelite, and post-compressor makeup by the manual. These agree because the gain sits between the compressor and the limiter.

### Gaps
- No hint-bar transcription for ATT, REL, SUSTAIN, KNEE, RATIO (max or infinity), SAT, GATE THRESH or GATE REL. Default values for these were also not found. YouTube transcripts and Packt/Cookbook full text were not reachable.
- Minimum CEIL, GAIN range and THRESH minimum were not found.
- Tapers: no source states them.
- Raw-to-unit scaling for the limiter is not in DawVert. DawVert converts the limiter to a generic limiter with fixed 2 ms attack and 100 ms release, ignoring its stored values.
- Factory presets: no list of shipped Fruity Limiter preset names or values was found. Searches for "Loud" or "Master" presets returned nothing. The only "Default" preset reference is FL Studio Mobile's limiter.

## Popular presets shipped with FL

### Takeaway
Not found. No public source lists Fruity Limiter or Fruity Compressor factory preset names or their values.

### Cited Findings
- FL Studio Mobile's Limiter has a "Default" preset menu ("tap the 'Default'"). This is the mobile app, not the desktop plugin. — [FL Mobile Limiter manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/FL%20Studio%20Mobile_Module_Limiter.htm)
- The desktop manual names no presets. — [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Limiter.htm)

### Inferences
- The only reproducible "preset" is the start-up state. That state is ambiguous: CEIL 0 dB is agreed, GAIN is 0 dB (manual) vs +5.5 dB (2012 tutorial).

### Gaps
- Preset names and values need an FL Studio install: Presets/Plugin presets/Effects/Fruity Limiter/*.fst. They can be decoded with the DawVert struct above.

## Fruity Compressor default state and ranges

### Takeaway
The ranges are firmly documented and line up exactly with the reverse-engineered storage. Threshold is stored in 0.1 dB steps, ratio in 0.1 steps, gain in 0.1 dB steps, attack in 0.1 ms steps and release in 1 ms steps. Type is 0 to 7. No source states the default values.

### Cited Findings
- Manual ranges [IL]: threshold 0.0 to −60.0 dB, ratio 0.4:1 to 30:1, gain −30.0 to +30.0 dB, attack 0.0 to 400.0 ms, release 1 to 4000 ms. Types are Hard, Medium, Vintage and Soft, plus the four /R versions; knee widths 0/6/7/15 dB. — [IL manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Fruity%20Compressor.htm)
- Stored state [RE]: version, threshold (signed int, −600..0), ratio (max 300), gain (max 300), attack (max 4000), release (max 4000), type (max 8). — [fl_studio.ddef](https://github.com/DawVert/DawVert/blob/main/data_main/datadef/fl_studio.ddef), [fl_studio.dset](https://github.com/DawVert/DawVert/blob/main/data_main/dataset/fl_studio.dset)
- Unit scaling used by DawVert [RE]: threshold/10 (dB), ratio/10, gain/10 (dB), attack/10000 (s), release/1000 (s). Type decode: `type>>2` = TCR on/off, `type%4` = knee 0/6/7/15 dB. So 0..3 are Hard/Medium/Vintage/Soft and 4..7 are the /R versions. — [universal__n_flstudio.py](https://github.com/DawVert/DawVert/blob/main/plugins/plugconv/universal__n_flstudio.py)
- Tutorials give no defaults; mixelite says its screenshot values "are just where the plugin sat in the video". — [mixelite](https://mixelite.com/blog/how-to-use-a-compressor-like-a-pro-fl-studio-guide/); [music-prod](https://music-prod.com/tutorials/fl-studio/how-to-use-fruity-compressor)
- Quoted starting settings [tut]: ratio about 2:1 to 4:1 — [mixelite](https://mixelite.com/blog/how-to-use-a-compressor-like-a-pro-fl-studio-guide/).

### Inferences
- Resolution [inf]: ratio is stored in 0.1 steps (0.4:1 = raw 4, 30:1 = raw 300). Gain "max 300" in DawVert means ±30.0 dB, so it is presumably signed, matching the manual. Attack has 0.1 ms resolution (raw 4000 = 400.0 ms) and release 1 ms (raw 4000 = 4000 ms). This matches the manual's display precision ("0.0 to 400.0 ms", "1 to 4000 ms").
- DawVert's dset lists type max 8 while the decode uses values 0..7. 8 is probably an exclusive or loose bound [inf].

### Gaps
- Fruity Compressor factory default values (threshold, ratio, gain, attack, release, type) were not found in any source.
- Taper of each knob (whether the ratio or time knobs are logarithmic): not found.
